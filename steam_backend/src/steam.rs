use std::ffi::{CStr, CString, c_char, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::{Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::AppId;
use crate::error::Error;
use crate::games::{Game, GameListEntry};
use crate::schema::{Schema, ValueKind};
use crate::stats::{AchievementState, CommitReport, GameStats, StatValue, UserStats};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn FreeLibrary(module: *mut c_void) -> i32;
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    fn GetLastError() -> u32;
}

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(
        key: *mut c_void,
        subkey: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        len: *mut u32,
    ) -> i32;
}

const HKEY_CURRENT_USER: isize = 0x8000_0001_u32 as i32 as isize;
const HKEY_LOCAL_MACHINE: isize = 0x8000_0002_u32 as i32 as isize;
const RRF_RT_REG_SZ: u32 = 0x2;
const RRF_SUBKEY_WOW6464KEY: u32 = 0x1_0000;
const RRF_SUBKEY_WOW6432KEY: u32 = 0x2_0000;
const LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR: u32 = 0x0000_0100;
const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;
const RESTRICTED_DLL_LOAD_FLAGS: u32 =
    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32;
const ERROR_INVALID_PARAMETER: u32 = 87;

const STORE_ASSETS: &str = "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps";
const COMMUNITY_IMAGES: &str = "https://cdn.steamstatic.com/steamcommunity/public/images/apps";

const CALLBACK_API_CALL_COMPLETED: i32 = 703;
const CALLBACK_USER_STATS_RECEIVED: i32 = 1101;
const CALLBACK_USER_STATS_STORED: i32 = 1102;
const USER_STATS_RECEIVED_MIN_SIZE: usize = 20;
const USER_STATS_RECEIVED_SIZE: usize = 24;
const MAX_API_CALL_RESULT_SIZE: usize = 4096;

fn wide(s: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn registry_string(root: isize, subkey: &str, value: &str, flags: u32) -> Option<String> {
    let (subkey, value) = (wide(subkey), wide(value));
    let root = root as *mut c_void;
    let flags = RRF_RT_REG_SZ | flags;
    let mut len = 0u32;
    let status = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value.as_ptr(),
            flags,
            ptr::null_mut(),
            ptr::null_mut(),
            &mut len,
        )
    };
    if status != 0 {
        return None;
    }
    let mut buf = vec![0u16; (len as usize).div_ceil(2)];
    let status = unsafe {
        RegGetValueW(
            root,
            subkey.as_ptr(),
            value.as_ptr(),
            flags,
            ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if status != 0 {
        return None;
    }
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]))
}

fn normalize_steam_dir(raw: &str) -> Option<PathBuf> {
    let normalized = raw.replace('/', "\\");
    let path = PathBuf::from(normalized);
    path.is_absolute().then_some(path)
}

pub fn steam_install_dir() -> Option<PathBuf> {
    [
        (
            HKEY_LOCAL_MACHINE,
            "Software\\Valve\\Steam",
            "InstallPath",
            RRF_SUBKEY_WOW6464KEY,
        ),
        (
            HKEY_LOCAL_MACHINE,
            "Software\\Valve\\Steam",
            "InstallPath",
            RRF_SUBKEY_WOW6432KEY,
        ),
        (HKEY_CURRENT_USER, "Software\\Valve\\Steam", "SteamPath", 0),
    ]
    .into_iter()
    .filter_map(|(root, key, value, flags)| registry_string(root, key, value, flags))
    .filter_map(|raw| normalize_steam_dir(&raw))
    .find(|dir| dir.join("steamclient64.dll").is_file())
}

type CreateInterfaceFn = unsafe extern "C" fn(*const c_char, *mut i32) -> *mut c_void;
type GetCallbackFn = unsafe extern "C" fn(i32, *mut CallbackMsg, *mut i32) -> u8;
type FreeLastCallbackFn = unsafe extern "C" fn(i32) -> u8;

#[repr(C)]
struct CallbackMsg {
    user: i32,
    id: i32,
    param: *const u8,
    size: i32,
}

struct Module(*mut c_void);

unsafe impl Send for Module {}
unsafe impl Sync for Module {}

impl Drop for Module {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                FreeLibrary(self.0);
            }
        }
    }
}

struct Library {
    _module: Module,
    create_interface: CreateInterfaceFn,
    get_callback: GetCallbackFn,
    free_last_callback: FreeLastCallbackFn,
}

static LIBRARY: OnceLock<Library> = OnceLock::new();
static LIBRARY_INIT: Mutex<()> = Mutex::new(());

fn load_library_from_path(path: &Path) -> Result<Library, Error> {
    if !path.is_absolute() {
        return Err(Error::LoadLibrary {
            path: path.to_path_buf(),
            code: ERROR_INVALID_PARAMETER,
        });
    }
    let handle = unsafe {
        LoadLibraryExW(
            wide(path).as_ptr(),
            ptr::null_mut(),
            RESTRICTED_DLL_LOAD_FLAGS,
        )
    };
    if handle.is_null() {
        let code = unsafe { GetLastError() };
        return Err(Error::LoadLibrary {
            path: path.to_path_buf(),
            code,
        });
    }
    let module = Module(handle);
    let export = |name: &'static CStr| {
        let address = unsafe { GetProcAddress(module.0, name.as_ptr()) };
        if address.is_null() {
            Err(Error::MissingExport(name.to_str().unwrap_or_default()))
        } else {
            Ok(address)
        }
    };
    let create_interface = unsafe {
        std::mem::transmute::<*mut c_void, CreateInterfaceFn>(export(c"CreateInterface")?)
    };
    let get_callback = unsafe {
        std::mem::transmute::<*mut c_void, GetCallbackFn>(export(c"Steam_BGetCallback")?)
    };
    let free_last_callback = unsafe {
        std::mem::transmute::<*mut c_void, FreeLastCallbackFn>(export(c"Steam_FreeLastCallback")?)
    };
    Ok(Library {
        _module: module,
        create_interface,
        get_callback,
        free_last_callback,
    })
}

fn library(steam_dir: &Path) -> Result<&'static Library, Error> {
    if let Some(library) = LIBRARY.get() {
        return Ok(library);
    }
    let _guard = LIBRARY_INIT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(library) = LIBRARY.get() {
        return Ok(library);
    }
    let path = steam_dir.join("steamclient64.dll");
    let loaded = load_library_from_path(&path)?;
    Ok(LIBRARY.get_or_init(|| loaded))
}

#[derive(Clone, Copy)]
struct Interface(*mut c_void);

impl Interface {
    const NULL: Interface = Interface(ptr::null_mut());

    fn require(address: *mut c_void, version: &'static CStr) -> Result<Interface, Error> {
        if address.is_null() {
            Err(Error::MissingInterface(
                version.to_str().unwrap_or_default(),
            ))
        } else {
            Ok(Interface(address))
        }
    }

    unsafe fn method<F: Copy>(self, index: usize) -> F {
        unsafe {
            let vtable = *(self.0 as *const *const *const c_void);
            std::mem::transmute_copy::<*const c_void, F>(&*vtable.add(index))
        }
    }
}

macro_rules! call {
    ($iface:expr, $index:expr, ($($arg:ty),*) -> $ret:ty $(, $val:expr)*) => {{
        let iface: Interface = $iface;
        unsafe {
            let f: unsafe extern "C" fn(*mut c_void $(, $arg)*) -> $ret = iface.method($index);
            f(iface.0 $(, $val)*)
        }
    }};
}

const STEAM_CLIENT: &CStr = c"SteamClient018";
const STEAM_UTILS: &CStr = c"SteamUtils005";
const STEAM_USER: &CStr = c"SteamUser012";
const STEAM_USER_STATS: &CStr = c"STEAMUSERSTATS_INTERFACE_VERSION013";
const STEAM_APPS_001: &CStr = c"STEAMAPPS_INTERFACE_VERSION001";
const STEAM_APPS_008: &CStr = c"STEAMAPPS_INTERFACE_VERSION008";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    ApiCallCompleted {
        handle: u64,
        callback_id: i32,
        param_size: u32,
    },
    UserStatsReceived {
        app: AppId,
        result: i32,
        steam_id: u64,
    },
    UserStatsStored {
        app: AppId,
        result: i32,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct QueuedEvent {
    user: i32,
    event: Event,
}

fn validate_app_env(app: AppId, actual: Option<&str>) -> Result<(), Error> {
    if app.0 == 0 {
        return Err(Error::NoApp);
    }
    let expected = app.to_string();
    if actual == Some(expected.as_str()) {
        Ok(())
    } else {
        Err(Error::AppIdEnvMismatch {
            expected: app,
            actual: actual.map(str::to_owned),
        })
    }
}

fn game_id_app(game_id: u64) -> Option<AppId> {
    let kind = ((game_id >> 24) & 0xFF) as u8;
    let app = (game_id & 0xFF_FFFF) as u32;
    match kind {
        0 if (game_id >> 32) == 0 && app != 0 => Some(AppId(app)),
        1 if app != 0 => Some(AppId(app)),
        _ => None,
    }
}

fn parse_user_stats_received(data: &[u8]) -> Option<(AppId, i32, u64)> {
    let game_id = u64::from_le_bytes(data.get(0..8)?.try_into().ok()?);
    let result = i32::from_le_bytes(data.get(8..12)?.try_into().ok()?);
    let steam_id = u64::from_le_bytes(data.get(12..20)?.try_into().ok()?);
    let app = game_id_app(game_id)?;
    Some((app, result, steam_id))
}

fn parse_event(id: i32, data: &[u8]) -> Option<Event> {
    let u64_at = |at: usize| Some(u64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?));
    let i32_at = |at: usize| Some(i32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    match id {
        CALLBACK_API_CALL_COMPLETED => Some(Event::ApiCallCompleted {
            handle: u64_at(0)?,
            callback_id: i32_at(8)?,
            param_size: u32_at(12)?,
        }),
        CALLBACK_USER_STATS_RECEIVED => {
            let (app, result, steam_id) = parse_user_stats_received(data)?;
            Some(Event::UserStatsReceived {
                app,
                result,
                steam_id,
            })
        }
        CALLBACK_USER_STATS_STORED => Some(Event::UserStatsStored {
            app: game_id_app(u64_at(0)?)?,
            result: i32_at(8)?,
        }),
        _ => None,
    }
}

pub struct Steam {
    library: &'static Library,
    steam_dir: PathBuf,
    app: Option<AppId>,
    client: Interface,
    pipe: i32,
    user: i32,
    utils: Interface,
    steam_user: Interface,
    user_stats: Interface,
    apps001: Interface,
    apps008: Interface,
}

unsafe impl Send for Steam {}

impl Steam {
    pub fn connect(app: Option<AppId>) -> Result<Steam, Error> {
        if let Some(app) = app {
            validate_app_env(app, std::env::var("SteamAppId").ok().as_deref())?;
        }
        let steam_dir = steam_install_dir().ok_or(Error::SteamNotInstalled)?;
        let library = library(&steam_dir)?;
        let client = Interface::require(
            unsafe { (library.create_interface)(STEAM_CLIENT.as_ptr(), ptr::null_mut()) },
            STEAM_CLIENT,
        )?;
        let mut steam = Steam {
            library,
            steam_dir,
            app,
            client,
            pipe: 0,
            user: 0,
            utils: Interface::NULL,
            steam_user: Interface::NULL,
            user_stats: Interface::NULL,
            apps001: Interface::NULL,
            apps008: Interface::NULL,
        };
        steam.pipe = call!(client, 0, () -> i32);
        if steam.pipe <= 0 {
            steam.pipe = 0;
            return Err(Error::CreatePipe);
        }
        steam.user = call!(client, 2, (i32) -> i32, steam.pipe);
        if steam.user <= 0 {
            steam.user = 0;
            return Err(Error::ConnectUser);
        }
        let (pipe, user) = (steam.pipe, steam.user);
        steam.utils = Interface::require(
            call!(client, 9, (i32, *const c_char) -> *mut c_void, pipe, STEAM_UTILS.as_ptr()),
            STEAM_UTILS,
        )?;
        if let Some(expected) = app {
            let actual = AppId(call!(steam.utils, 9, () -> u32));
            if actual != expected {
                return Err(Error::AppIdMismatch { expected, actual });
            }
        }
        let user_interface = |index: usize, version: &'static CStr| {
            Interface::require(
                call!(
                    client, index,
                    (i32, i32, *const c_char) -> *mut c_void,
                    user, pipe, version.as_ptr()
                ),
                version,
            )
        };
        steam.steam_user = user_interface(5, STEAM_USER)?;
        steam.user_stats = user_interface(13, STEAM_USER_STATS)?;
        steam.apps001 = user_interface(15, STEAM_APPS_001)?;
        steam.apps008 = user_interface(15, STEAM_APPS_008)?;
        Ok(steam)
    }

    pub fn steam_dir(&self) -> &Path {
        &self.steam_dir
    }

    pub fn app_id(&self) -> Option<AppId> {
        self.app
    }

    pub fn is_logged_in(&self) -> bool {
        call!(self.steam_user, 1, () -> u8) != 0
    }

    pub fn steam_id(&self) -> u64 {
        let mut id = 0u64;
        call!(self.steam_user, 2, (*mut u64) -> *mut u64, &mut id);
        id
    }

    pub fn language(&self) -> String {
        let language = call!(self.apps008, 4, () -> *const c_char);
        if language.is_null() {
            return "english".to_owned();
        }
        let language = unsafe { CStr::from_ptr(language) }
            .to_string_lossy()
            .into_owned();
        if language.is_empty() {
            "english".to_owned()
        } else {
            language
        }
    }

    pub fn owns(&self, app: AppId) -> bool {
        call!(self.apps008, 6, (u32) -> u8, app.0) != 0
    }

    pub fn app_data(&self, app: AppId, key: &str) -> Option<String> {
        let key = CString::new(key).ok()?;
        let mut buf = [0u8; 1024];
        let len = call!(
            self.apps001, 0,
            (u32, *const c_char, *mut u8, i32) -> i32,
            app.0, key.as_ptr(), buf.as_mut_ptr(), buf.len() as i32
        );
        if len <= 0 {
            return None;
        }
        let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
        Some(String::from_utf8_lossy(&buf[..end]).into_owned()).filter(|s| !s.is_empty())
    }

    pub fn app_name(&self, app: AppId) -> Option<String> {
        self.app_data(app, "name")
    }

    pub fn logo_url(&self, app: AppId) -> Option<String> {
        let language = self.language();
        let capsule = |language: &str| self.app_data(app, &format!("small_capsule/{language}"));
        let small_capsule = capsule(&language).or_else(|| {
            (language != "english")
                .then(|| capsule("english"))
                .flatten()
        });
        if let Some(file) = small_capsule {
            return Some(format!("{STORE_ASSETS}/{app}/{file}"));
        }
        self.app_data(app, "logo")
            .map(|logo| format!("{COMMUNITY_IMAGES}/{app}/{logo}.jpg"))
    }

    pub fn owned_games(&self, list: &[GameListEntry]) -> Vec<Game> {
        let mut games: Vec<Game> = list
            .iter()
            .filter(|entry| self.owns(entry.app_id))
            .map(|entry| Game {
                app_id: entry.app_id,
                kind: entry.kind,
                name: self
                    .app_name(entry.app_id)
                    .unwrap_or_else(|| format!("App {}", entry.app_id)),
                logo_url: self.logo_url(entry.app_id),
            })
            .collect();
        games.sort_by_cached_key(|game| game.name.to_lowercase());
        games
    }

    pub fn load_stats(&mut self, timeout: Duration) -> Result<GameStats, Error> {
        let app = self.app.ok_or(Error::NoApp)?;
        let steam_id = self.steam_id();
        if steam_id == 0 {
            return Err(Error::ConnectUser);
        }
        self.drain_events();
        let call = call!(self.user_stats, 15, (u64) -> u64, steam_id);
        if call == 0 {
            return Err(Error::RequestStats);
        }
        let result = self.wait_user_stats_received(app, steam_id, call, timeout)?;
        if result != 1 {
            return Err(Error::Steam(result, "loading stats"));
        }
        let schema = Schema::load(&self.steam_dir, app, &self.language())?;
        Ok(GameStats::read(app, schema, self))
    }

    pub fn commit(
        &mut self,
        stats: &mut GameStats,
        timeout: Duration,
    ) -> Result<CommitReport, Error> {
        let app = self.app.ok_or(Error::NoApp)?;
        if stats.app_id() != app {
            return Err(Error::AppIdMismatch {
                expected: app,
                actual: stats.app_id(),
            });
        }
        self.drain_events();
        let staged = stats.stage_and_store(self)?;
        if staged.report != CommitReport::default() {
            if let Err(err) = self.wait_stored(app, timeout, "storing stats") {
                if matches!(err, Error::Steam(_, _)) {
                    stats.rollback_staged(&staged, self);
                }
                return Err(err);
            }
            stats.accept_committed(&staged, self);
        }
        Ok(staged.report)
    }

    pub fn reset_all_stats(
        &mut self,
        achievements_too: bool,
        timeout: Duration,
    ) -> Result<(), Error> {
        let app = self.app.ok_or(Error::NoApp)?;
        self.drain_events();
        if call!(self.user_stats, 20, (u8) -> u8, u8::from(achievements_too)) == 0 {
            return Err(Error::ResetRejected);
        }
        self.wait_stored(app, timeout, "resetting stats")
    }

    fn read_user_stats_call_result(
        &self,
        call: u64,
        param_size: usize,
        app: AppId,
        steam_id: u64,
    ) -> Result<Option<i32>, Error> {
        if !(USER_STATS_RECEIVED_MIN_SIZE..=MAX_API_CALL_RESULT_SIZE).contains(&param_size) {
            return Err(Error::RequestStats);
        }
        let mut buf = vec![0u8; param_size];
        let mut failed = 0u8;
        let ok = call!(
            self.utils,
            13,
            (u64, *mut u8, i32, i32, *mut u8) -> u8,
            call,
            buf.as_mut_ptr(),
            buf.len() as i32,
            CALLBACK_USER_STATS_RECEIVED,
            &mut failed
        );
        if ok == 0 {
            return Ok(None);
        }
        if failed != 0 {
            let reason = call!(self.utils, 12, (u64) -> i32, call);
            return Err(Error::Steam(reason, "loading stats"));
        }
        let Some((got_app, result, got_steam_id)) = parse_user_stats_received(&buf) else {
            return Err(Error::RequestStats);
        };
        if got_app != app || got_steam_id != steam_id {
            return Err(Error::RequestStats);
        }
        Ok(Some(result))
    }

    fn wait_user_stats_received(
        &mut self,
        app: AppId,
        steam_id: u64,
        call: u64,
        timeout: Duration,
    ) -> Result<i32, Error> {
        let deadline = Instant::now() + timeout;
        loop {
            let events = self.drain_events();
            let mut completed = false;
            for queued in &events {
                if let Event::ApiCallCompleted {
                    handle,
                    callback_id,
                    param_size,
                } = queued.event
                    && (queued.user == self.user || queued.user == 0)
                    && handle == call
                {
                    if callback_id != CALLBACK_USER_STATS_RECEIVED {
                        return Err(Error::RequestStats);
                    }
                    completed = true;
                    if let Some(result) =
                        self.read_user_stats_call_result(call, param_size as usize, app, steam_id)?
                    {
                        return Ok(result);
                    }
                }
            }
            let mut failed = 0u8;
            if call!(self.utils, 11, (u64, *mut u8) -> u8, call, &mut failed) != 0 {
                if failed != 0 {
                    let reason = call!(self.utils, 12, (u64) -> i32, call);
                    return Err(Error::Steam(reason, "loading stats"));
                }
                completed = true;
                if let Some(result) =
                    self.read_user_stats_call_result(call, USER_STATS_RECEIVED_SIZE, app, steam_id)?
                {
                    return Ok(result);
                }
            }
            if completed {
                for queued in &events {
                    if let Event::UserStatsReceived {
                        app: got_app,
                        result,
                        steam_id: got_steam_id,
                    } = queued.event
                        && queued.user == self.user
                        && got_app == app
                        && got_steam_id == steam_id
                    {
                        return Ok(result);
                    }
                }
            }
            if Instant::now() >= deadline {
                return Err(Error::Timeout);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn wait_stored(
        &mut self,
        app: AppId,
        timeout: Duration,
        action: &'static str,
    ) -> Result<(), Error> {
        let expected_user = self.user;
        let result = self.wait_for(timeout, |queued| match queued.event {
            Event::UserStatsStored { app: got, result }
                if queued.user == expected_user && got == app =>
            {
                Some(result)
            }
            _ => None,
        })?;
        if result == 1 {
            Ok(())
        } else {
            Err(Error::Steam(result, action))
        }
    }

    fn wait_for<T>(
        &mut self,
        timeout: Duration,
        mut pick: impl FnMut(QueuedEvent) -> Option<T>,
    ) -> Result<T, Error> {
        let deadline = Instant::now() + timeout;
        loop {
            if let Some(found) = self.drain_events().into_iter().find_map(&mut pick) {
                return Ok(found);
            }
            if Instant::now() >= deadline {
                return Err(Error::Timeout);
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn drain_events(&mut self) -> Vec<QueuedEvent> {
        let mut events = Vec::new();
        let mut message = CallbackMsg {
            user: 0,
            id: 0,
            param: ptr::null(),
            size: 0,
        };
        let mut call = 0;
        while unsafe { (self.library.get_callback)(self.pipe, &mut message, &mut call) } != 0 {
            let data = if message.param.is_null() || message.size <= 0 {
                &[][..]
            } else {
                unsafe { std::slice::from_raw_parts(message.param, message.size as usize) }
            };
            if let Some(event) = parse_event(message.id, data) {
                events.push(QueuedEvent {
                    user: message.user,
                    event,
                });
            }
            unsafe { (self.library.free_last_callback)(self.pipe) };
        }
        events
    }
}

fn c_name(id: &str) -> Option<CString> {
    CString::new(id).ok()
}

impl UserStats for Steam {
    fn achievement(&self, id: &str) -> Option<AchievementState> {
        let name = c_name(id)?;
        let (mut unlocked, mut unlock_time) = (0u8, 0u32);
        let ok = call!(
            self.user_stats, 8,
            (*const c_char, *mut u8, *mut u32) -> u8,
            name.as_ptr(), &mut unlocked, &mut unlock_time
        );
        (ok != 0).then_some(AchievementState {
            unlocked: unlocked != 0,
            unlock_time,
        })
    }

    fn stat(&self, id: &str, kind: ValueKind) -> Option<StatValue> {
        let name = c_name(id)?;
        match kind {
            ValueKind::Int => {
                let mut value = 0i32;
                let ok = call!(self.user_stats, 1, (*const c_char, *mut i32) -> u8, name.as_ptr(), &mut value);
                (ok != 0).then_some(StatValue::Int(value))
            }
            ValueKind::Float => {
                let mut value = 0f32;
                let ok = call!(self.user_stats, 0, (*const c_char, *mut f32) -> u8, name.as_ptr(), &mut value);
                (ok != 0).then_some(StatValue::Float(value))
            }
        }
    }

    fn set_achievement(&mut self, id: &str, unlocked: bool) -> bool {
        let Some(name) = c_name(id) else {
            return false;
        };
        let ok = if unlocked {
            call!(self.user_stats, 6, (*const c_char) -> u8, name.as_ptr())
        } else {
            call!(self.user_stats, 7, (*const c_char) -> u8, name.as_ptr())
        };
        ok != 0
    }

    fn set_stat(&mut self, id: &str, value: StatValue) -> bool {
        let Some(name) = c_name(id) else {
            return false;
        };
        let ok = match value {
            StatValue::Int(v) => {
                call!(self.user_stats, 3, (*const c_char, i32) -> u8, name.as_ptr(), v)
            }
            StatValue::Float(v) => {
                call!(self.user_stats, 2, (*const c_char, f32) -> u8, name.as_ptr(), v)
            }
        };
        ok != 0
    }

    fn store_stats(&mut self) -> bool {
        call!(self.user_stats, 9, () -> u8) != 0
    }
}

impl Drop for Steam {
    fn drop(&mut self) {
        if self.pipe <= 0 {
            return;
        }
        if self.user > 0 {
            call!(self.client, 4, (i32, i32) -> (), self.pipe, self.user);
        }
        call!(self.client, 1, (i32) -> u8, self.pipe);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::{HashMap, VecDeque};

    use super::*;
    use crate::schema::fixture;

    fn user_stats_received_payload(game_id: u64, result: i32, steam_id: u64) -> Vec<u8> {
        let mut data = Vec::with_capacity(24);
        data.extend_from_slice(&game_id.to_le_bytes());
        data.extend_from_slice(&result.to_le_bytes());
        data.extend_from_slice(&steam_id.to_le_bytes());
        data.extend_from_slice(&[0; 4]);
        data
    }

    fn user_stats_stored_payload(game_id: u64, result: i32) -> Vec<u8> {
        let mut data = Vec::with_capacity(16);
        data.extend_from_slice(&game_id.to_le_bytes());
        data.extend_from_slice(&result.to_le_bytes());
        data.extend_from_slice(&[0; 4]);
        data
    }

    fn api_call_completed_payload(handle: u64, callback_id: i32, param_size: u32) -> Vec<u8> {
        let mut data = Vec::with_capacity(16);
        data.extend_from_slice(&handle.to_le_bytes());
        data.extend_from_slice(&callback_id.to_le_bytes());
        data.extend_from_slice(&param_size.to_le_bytes());
        data
    }

    #[test]
    fn parses_stats_and_api_call_callbacks_with_windows_packing() {
        let steam_id = 76561198000000001u64;
        assert_eq!(
            parse_event(
                CALLBACK_USER_STATS_RECEIVED,
                &user_stats_received_payload(480, 1, steam_id)
            ),
            Some(Event::UserStatsReceived {
                app: AppId(480),
                result: 1,
                steam_id,
            })
        );
        let mod_game_id = (0x1234_5678_u64 << 32) | (1u64 << 24) | 480;
        assert_eq!(
            parse_event(
                CALLBACK_USER_STATS_RECEIVED,
                &user_stats_received_payload(mod_game_id, 1, steam_id)[..20]
            ),
            Some(Event::UserStatsReceived {
                app: AppId(480),
                result: 1,
                steam_id,
            })
        );
        assert_eq!(
            parse_event(
                CALLBACK_USER_STATS_RECEIVED,
                &user_stats_received_payload(480, 1, steam_id)[..19]
            ),
            None
        );
        let shortcut_game_id = (2u64 << 24) | 480;
        assert_eq!(
            parse_event(
                CALLBACK_USER_STATS_STORED,
                &user_stats_stored_payload(shortcut_game_id, 1)
            ),
            None
        );
        let corrupt_app_game_id = (1u64 << 56) | 480;
        assert_eq!(
            parse_event(
                CALLBACK_USER_STATS_STORED,
                &user_stats_stored_payload(corrupt_app_game_id, 1)
            ),
            None
        );
        assert_eq!(
            parse_event(
                CALLBACK_USER_STATS_STORED,
                &user_stats_stored_payload(480, 8)[..12]
            ),
            Some(Event::UserStatsStored {
                app: AppId(480),
                result: 8,
            })
        );
        assert_eq!(
            parse_event(
                CALLBACK_USER_STATS_STORED,
                &user_stats_stored_payload(480, 1)[..10]
            ),
            None
        );
        assert_eq!(
            parse_event(
                CALLBACK_API_CALL_COMPLETED,
                &api_call_completed_payload(99, CALLBACK_USER_STATS_RECEIVED, 24)
            ),
            Some(Event::ApiCallCompleted {
                handle: 99,
                callback_id: CALLBACK_USER_STATS_RECEIVED,
                param_size: 24,
            })
        );
        assert_eq!(parse_event(304, &user_stats_stored_payload(480, 1)), None);
    }

    #[test]
    fn callback_message_matches_steam_layout() {
        assert_eq!(std::mem::size_of::<CallbackMsg>(), 24);
        assert_eq!(std::mem::offset_of!(CallbackMsg, param), 8);
        assert_eq!(std::mem::offset_of!(CallbackMsg, size), 16);
    }

    #[test]
    fn validates_parent_launched_steam_app_id() {
        assert!(matches!(
            validate_app_env(AppId(0), Some("0")),
            Err(Error::NoApp)
        ));
        assert!(matches!(
            validate_app_env(AppId(480), None),
            Err(Error::AppIdEnvMismatch {
                expected: AppId(480),
                actual: None,
            })
        ));
        assert!(matches!(
            validate_app_env(AppId(480), Some("440")),
            Err(Error::AppIdEnvMismatch {
                expected: AppId(480),
                actual: Some(ref actual),
            }) if actual == "440"
        ));
        assert!(validate_app_env(AppId(480), Some("480")).is_ok());
    }

    #[test]
    fn normalizes_steam_install_paths() {
        assert_eq!(
            normalize_steam_dir("C:/Program Files (x86)/Steam"),
            Some(PathBuf::from("C:\\Program Files (x86)\\Steam"))
        );
        assert_eq!(normalize_steam_dir("relative\\Steam"), None);
    }

    #[test]
    fn restricted_dll_loader_rejects_relative_paths_and_missing_exports() {
        assert!(matches!(
            load_library_from_path(Path::new("steamclient64.dll")),
            Err(Error::LoadLibrary {
                code: ERROR_INVALID_PARAMETER,
                ..
            })
        ));
        let kernel32 =
            PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
                .join("System32")
                .join("kernel32.dll");
        assert!(matches!(
            load_library_from_path(&kernel32),
            Err(Error::MissingExport("CreateInterface"))
        ));
    }

    struct FakeCallback {
        user: i32,
        id: i32,
        payload: Vec<u8>,
    }

    struct FakeCallResult {
        completed: bool,
        failed: bool,
        failure_reason: i32,
        payload: Vec<u8>,
    }

    struct FakeSteamState {
        steam_id: u64,
        next_call: u64,
        callbacks: VecDeque<FakeCallback>,
        current_callback: Option<Vec<u8>>,
        call_results: HashMap<u64, FakeCallResult>,
        achievements: HashMap<String, AchievementState>,
        stats: HashMap<String, StatValue>,
        store_callbacks: VecDeque<FakeCallback>,
        lifecycle_log: Vec<String>,
    }

    thread_local! {
        static FAKE_STATE: RefCell<Option<FakeSteamState>> = const { RefCell::new(None) };
    }

    fn with_fake<R>(f: impl FnOnce(&mut FakeSteamState) -> R) -> R {
        FAKE_STATE.with(|slot| f(slot.borrow_mut().as_mut().expect("fake state installed")))
    }

    unsafe extern "C" fn fake_create_interface(_: *const c_char, _: *mut i32) -> *mut c_void {
        ptr::null_mut()
    }

    unsafe extern "C" fn fake_get_callback(
        _pipe: i32,
        message: *mut CallbackMsg,
        call: *mut i32,
    ) -> u8 {
        with_fake(|state| {
            let Some(next) = state.callbacks.pop_front() else {
                return 0;
            };
            state.current_callback = Some(next.payload);
            let data = state.current_callback.as_ref().unwrap();
            unsafe {
                (*message).user = next.user;
                (*message).id = next.id;
                (*message).param = data.as_ptr();
                (*message).size = data.len() as i32;
                *call = 0;
            }
            1
        })
    }

    unsafe extern "C" fn fake_free_last_callback(_pipe: i32) -> u8 {
        with_fake(|state| {
            state.current_callback = None;
            1
        })
    }

    unsafe extern "C" fn fake_release_pipe(_self: *mut c_void, pipe: i32) -> u8 {
        with_fake(|state| {
            state.lifecycle_log.push(format!("release_pipe:{pipe}"));
            1
        })
    }

    unsafe extern "C" fn fake_release_user(_self: *mut c_void, pipe: i32, user: i32) {
        with_fake(|state| {
            state
                .lifecycle_log
                .push(format!("release_user:{pipe}:{user}"));
        })
    }

    unsafe extern "C" fn fake_logged_on(_self: *mut c_void) -> u8 {
        1
    }

    unsafe extern "C" fn fake_get_steam_id(_self: *mut c_void, out: *mut u64) -> *mut u64 {
        with_fake(|state| {
            unsafe { *out = state.steam_id };
            out
        })
    }

    unsafe extern "C" fn fake_is_api_call_completed(
        _self: *mut c_void,
        call: u64,
        failed: *mut u8,
    ) -> u8 {
        with_fake(|state| {
            let Some(entry) = state.call_results.get(&call) else {
                return 0;
            };
            if !entry.completed {
                return 0;
            }
            unsafe { *failed = u8::from(entry.failed) };
            1
        })
    }

    unsafe extern "C" fn fake_get_api_call_failure_reason(_self: *mut c_void, call: u64) -> i32 {
        with_fake(|state| {
            state
                .call_results
                .get(&call)
                .map_or(0, |entry| entry.failure_reason)
        })
    }

    unsafe extern "C" fn fake_get_api_call_result(
        _self: *mut c_void,
        call: u64,
        buf: *mut u8,
        len: i32,
        expected_callback: i32,
        failed: *mut u8,
    ) -> u8 {
        with_fake(|state| {
            if expected_callback != CALLBACK_USER_STATS_RECEIVED {
                return 0;
            }
            let Some(entry) = state.call_results.get(&call) else {
                return 0;
            };
            if !entry.completed {
                return 0;
            }
            unsafe { *failed = u8::from(entry.failed) };
            if entry.failed {
                return 1;
            }
            let len = len.max(0) as usize;
            if len < entry.payload.len() {
                return 0;
            }
            unsafe {
                ptr::copy_nonoverlapping(entry.payload.as_ptr(), buf, entry.payload.len());
            }
            1
        })
    }

    unsafe extern "C" fn fake_get_stat_float(
        _self: *mut c_void,
        name: *const c_char,
        out: *mut f32,
    ) -> u8 {
        let key = unsafe { CStr::from_ptr(name) }.to_str().unwrap();
        with_fake(|state| match state.stats.get(key) {
            Some(StatValue::Float(v)) => {
                unsafe { *out = *v };
                1
            }
            _ => 0,
        })
    }

    unsafe extern "C" fn fake_get_stat_int(
        _self: *mut c_void,
        name: *const c_char,
        out: *mut i32,
    ) -> u8 {
        let key = unsafe { CStr::from_ptr(name) }.to_str().unwrap();
        with_fake(|state| match state.stats.get(key) {
            Some(StatValue::Int(v)) => {
                unsafe { *out = *v };
                1
            }
            _ => 0,
        })
    }

    unsafe extern "C" fn fake_set_stat_float(
        _self: *mut c_void,
        name: *const c_char,
        value: f32,
    ) -> u8 {
        let key = unsafe { CStr::from_ptr(name) }.to_str().unwrap();
        with_fake(|state| {
            state.stats.insert(key.to_owned(), StatValue::Float(value));
            1
        })
    }

    unsafe extern "C" fn fake_set_stat_int(
        _self: *mut c_void,
        name: *const c_char,
        value: i32,
    ) -> u8 {
        let key = unsafe { CStr::from_ptr(name) }.to_str().unwrap();
        with_fake(|state| {
            state.stats.insert(key.to_owned(), StatValue::Int(value));
            1
        })
    }

    unsafe extern "C" fn fake_set_achievement(_self: *mut c_void, name: *const c_char) -> u8 {
        let key = unsafe { CStr::from_ptr(name) }.to_str().unwrap();
        with_fake(|state| {
            state.achievements.insert(
                key.to_owned(),
                AchievementState {
                    unlocked: true,
                    unlock_time: 1_700_000_000,
                },
            );
            1
        })
    }

    unsafe extern "C" fn fake_clear_achievement(_self: *mut c_void, name: *const c_char) -> u8 {
        let key = unsafe { CStr::from_ptr(name) }.to_str().unwrap();
        with_fake(|state| {
            state.achievements.insert(
                key.to_owned(),
                AchievementState {
                    unlocked: false,
                    unlock_time: 0,
                },
            );
            1
        })
    }

    unsafe extern "C" fn fake_get_achievement_and_unlock_time(
        _self: *mut c_void,
        name: *const c_char,
        unlocked: *mut u8,
        unlock_time: *mut u32,
    ) -> u8 {
        let key = unsafe { CStr::from_ptr(name) }.to_str().unwrap();
        with_fake(|state| {
            let Some(found) = state.achievements.get(key) else {
                return 0;
            };
            unsafe {
                *unlocked = u8::from(found.unlocked);
                *unlock_time = found.unlock_time;
            }
            1
        })
    }

    unsafe extern "C" fn fake_store_stats(_self: *mut c_void) -> u8 {
        with_fake(|state| {
            while let Some(cb) = state.store_callbacks.pop_front() {
                state.callbacks.push_back(cb);
            }
            1
        })
    }

    unsafe extern "C" fn fake_request_user_stats(_self: *mut c_void, _steam_id: u64) -> u64 {
        with_fake(|state| state.next_call)
    }

    unsafe extern "C" fn fake_language(_self: *mut c_void) -> *const c_char {
        c"english".as_ptr()
    }

    #[repr(C)]
    struct FakeObject<const N: usize> {
        vtable: *const [*const c_void; N],
    }

    static FAKE_LIBRARY: Library = Library {
        _module: Module(ptr::null_mut()),
        create_interface: fake_create_interface,
        get_callback: fake_get_callback,
        free_last_callback: fake_free_last_callback,
    };

    struct FakeHarness {
        _client_vt: Box<[*const c_void; 16]>,
        client_obj: Box<FakeObject<16>>,
        _utils_vt: Box<[*const c_void; 16]>,
        utils_obj: Box<FakeObject<16>>,
        _user_vt: Box<[*const c_void; 4]>,
        user_obj: Box<FakeObject<4>>,
        _stats_vt: Box<[*const c_void; 22]>,
        stats_obj: Box<FakeObject<22>>,
        _apps8_vt: Box<[*const c_void; 8]>,
        apps8_obj: Box<FakeObject<8>>,
    }

    impl FakeHarness {
        fn build(steam_dir: PathBuf, app: AppId, pipe: i32, user: i32) -> (FakeHarness, Steam) {
            let mut client_vt = Box::new([ptr::null(); 16]);
            client_vt[1] = fake_release_pipe as *const c_void;
            client_vt[4] = fake_release_user as *const c_void;
            let mut client_obj = Box::new(FakeObject {
                vtable: &*client_vt,
            });

            let mut utils_vt = Box::new([ptr::null(); 16]);
            utils_vt[11] = fake_is_api_call_completed as *const c_void;
            utils_vt[12] = fake_get_api_call_failure_reason as *const c_void;
            utils_vt[13] = fake_get_api_call_result as *const c_void;
            let mut utils_obj = Box::new(FakeObject { vtable: &*utils_vt });

            let mut user_vt = Box::new([ptr::null(); 4]);
            user_vt[1] = fake_logged_on as *const c_void;
            user_vt[2] = fake_get_steam_id as *const c_void;
            let mut user_obj = Box::new(FakeObject { vtable: &*user_vt });

            let mut stats_vt = Box::new([ptr::null(); 22]);
            stats_vt[0] = fake_get_stat_float as *const c_void;
            stats_vt[1] = fake_get_stat_int as *const c_void;
            stats_vt[2] = fake_set_stat_float as *const c_void;
            stats_vt[3] = fake_set_stat_int as *const c_void;
            stats_vt[6] = fake_set_achievement as *const c_void;
            stats_vt[7] = fake_clear_achievement as *const c_void;
            stats_vt[8] = fake_get_achievement_and_unlock_time as *const c_void;
            stats_vt[9] = fake_store_stats as *const c_void;
            stats_vt[15] = fake_request_user_stats as *const c_void;
            let mut stats_obj = Box::new(FakeObject { vtable: &*stats_vt });

            let mut apps8_vt = Box::new([ptr::null(); 8]);
            apps8_vt[4] = fake_language as *const c_void;
            let mut apps8_obj = Box::new(FakeObject { vtable: &*apps8_vt });

            let steam = Steam {
                library: &FAKE_LIBRARY,
                steam_dir,
                app: Some(app),
                client: Interface((&mut *client_obj as *mut FakeObject<16>).cast()),
                pipe,
                user,
                utils: Interface((&mut *utils_obj as *mut FakeObject<16>).cast()),
                steam_user: Interface((&mut *user_obj as *mut FakeObject<4>).cast()),
                user_stats: Interface((&mut *stats_obj as *mut FakeObject<22>).cast()),
                apps001: Interface::NULL,
                apps008: Interface((&mut *apps8_obj as *mut FakeObject<8>).cast()),
            };

            let harness = FakeHarness {
                _client_vt: client_vt,
                client_obj,
                _utils_vt: utils_vt,
                utils_obj,
                _user_vt: user_vt,
                user_obj,
                _stats_vt: stats_vt,
                stats_obj,
                _apps8_vt: apps8_vt,
                apps8_obj,
            };
            let _ = (
                &harness.client_obj,
                &harness.utils_obj,
                &harness.user_obj,
                &harness.stats_obj,
                &harness.apps8_obj,
            );
            (harness, steam)
        }
    }

    fn base_fake_state() -> FakeSteamState {
        let mut achievements = HashMap::new();
        achievements.insert(
            "ACH_WIN".into(),
            AchievementState {
                unlocked: false,
                unlock_time: 0,
            },
        );
        let mut stats = HashMap::new();
        stats.insert("FeetTraveled".into(), StatValue::Float(2.5));
        FakeSteamState {
            steam_id: 76561198000000001,
            next_call: 77,
            callbacks: VecDeque::new(),
            current_callback: None,
            call_results: HashMap::new(),
            achievements,
            stats,
            store_callbacks: VecDeque::new(),
            lifecycle_log: Vec::new(),
        }
    }

    fn editable_fixture_stats(steam: &Steam) -> GameStats {
        let schema = Schema::parse(&fixture::schema_bytes(), AppId(480), "english").unwrap();
        GameStats::read(AppId(480), schema, steam)
    }

    #[test]
    fn commit_does_not_accept_when_store_callback_fails_and_rolls_back() {
        let mut state = base_fake_state();
        state.store_callbacks.push_back(FakeCallback {
            user: 99,
            id: CALLBACK_USER_STATS_STORED,
            payload: user_stats_stored_payload(480, 1),
        });
        state.store_callbacks.push_back(FakeCallback {
            user: 7,
            id: CALLBACK_USER_STATS_STORED,
            payload: user_stats_stored_payload(440, 1),
        });
        state.store_callbacks.push_back(FakeCallback {
            user: 7,
            id: CALLBACK_USER_STATS_STORED,
            payload: user_stats_stored_payload(480, 8),
        });
        FAKE_STATE.with(|slot| *slot.borrow_mut() = Some(state));

        let (_harness, mut steam) =
            FakeHarness::build(PathBuf::from("C:\\Steam"), AppId(480), 3, 7);
        let mut stats = editable_fixture_stats(&steam);
        stats.set_achievement("ACH_WIN", true).unwrap();
        stats.set_stat_text("FeetTraveled", "9.5").unwrap();

        let err = steam
            .commit(&mut stats, Duration::from_millis(50))
            .unwrap_err();
        assert!(matches!(err, Error::Steam(8, "storing stats")));
        assert!(stats.is_dirty());
        assert!(!stats.achievement("ACH_WIN").unwrap().was_unlocked());
        assert_eq!(
            stats.stat("FeetTraveled").unwrap().original(),
            StatValue::Float(2.5)
        );
        with_fake(|state| {
            assert!(!state.achievements["ACH_WIN"].unlocked);
            assert_eq!(state.stats["FeetTraveled"], StatValue::Float(2.5));
        });
    }

    #[test]
    fn commit_does_not_accept_when_store_callback_times_out() {
        FAKE_STATE.with(|slot| *slot.borrow_mut() = Some(base_fake_state()));
        let (_harness, mut steam) =
            FakeHarness::build(PathBuf::from("C:\\Steam"), AppId(480), 3, 7);
        let mut stats = editable_fixture_stats(&steam);
        stats.set_achievement("ACH_WIN", true).unwrap();

        let err = steam
            .commit(&mut stats, Duration::from_millis(15))
            .unwrap_err();
        assert!(matches!(err, Error::Timeout));
        assert!(stats.is_dirty());
        assert!(!stats.achievement("ACH_WIN").unwrap().was_unlocked());
    }

    #[test]
    fn commit_accepts_only_after_matching_store_callback_succeeds() {
        let mut state = base_fake_state();
        state.store_callbacks.push_back(FakeCallback {
            user: 99,
            id: CALLBACK_USER_STATS_STORED,
            payload: user_stats_stored_payload(480, 2),
        });
        state.store_callbacks.push_back(FakeCallback {
            user: 7,
            id: CALLBACK_USER_STATS_STORED,
            payload: user_stats_stored_payload(480, 1),
        });
        FAKE_STATE.with(|slot| *slot.borrow_mut() = Some(state));

        let (_harness, mut steam) =
            FakeHarness::build(PathBuf::from("C:\\Steam"), AppId(480), 3, 7);
        let mut stats = editable_fixture_stats(&steam);
        stats.set_achievement("ACH_WIN", true).unwrap();
        let report = steam.commit(&mut stats, Duration::from_millis(50)).unwrap();
        assert_eq!(
            report,
            CommitReport {
                achievements: 1,
                stats: 0,
            }
        );
        assert!(!stats.is_dirty());
        assert!(stats.achievement("ACH_WIN").unwrap().was_unlocked());
        assert!(
            stats
                .achievement("ACH_WIN")
                .unwrap()
                .unlocked_at()
                .is_some()
        );
    }

    #[test]
    fn wait_user_stats_matches_call_handle_and_ignores_stale_broadcasts() {
        let mut state = base_fake_state();
        let steam_id = state.steam_id;
        state.callbacks.push_back(FakeCallback {
            user: 7,
            id: CALLBACK_USER_STATS_RECEIVED,
            payload: user_stats_received_payload(480, 2, steam_id),
        });
        state.callbacks.push_back(FakeCallback {
            user: 7,
            id: CALLBACK_API_CALL_COMPLETED,
            payload: api_call_completed_payload(55, CALLBACK_USER_STATS_RECEIVED, 24),
        });
        state.callbacks.push_back(FakeCallback {
            user: 7,
            id: CALLBACK_API_CALL_COMPLETED,
            payload: api_call_completed_payload(77, CALLBACK_USER_STATS_RECEIVED, 24),
        });
        state.call_results.insert(
            77,
            FakeCallResult {
                completed: true,
                failed: false,
                failure_reason: 0,
                payload: user_stats_received_payload(480, 1, steam_id),
            },
        );
        FAKE_STATE.with(|slot| *slot.borrow_mut() = Some(state));

        let (_harness, mut steam) =
            FakeHarness::build(PathBuf::from("C:\\Steam"), AppId(480), 3, 7);
        let result = steam
            .wait_user_stats_received(AppId(480), steam_id, 77, Duration::from_millis(50))
            .unwrap();
        assert_eq!(result, 1);
    }

    #[test]
    fn wait_user_stats_reports_api_call_failure_immediately() {
        let mut state = base_fake_state();
        let steam_id = state.steam_id;
        state.callbacks.push_back(FakeCallback {
            user: 7,
            id: CALLBACK_API_CALL_COMPLETED,
            payload: api_call_completed_payload(77, CALLBACK_USER_STATS_RECEIVED, 24),
        });
        state.call_results.insert(
            77,
            FakeCallResult {
                completed: true,
                failed: true,
                failure_reason: 2,
                payload: Vec::new(),
            },
        );
        FAKE_STATE.with(|slot| *slot.borrow_mut() = Some(state));

        let (_harness, mut steam) =
            FakeHarness::build(PathBuf::from("C:\\Steam"), AppId(480), 3, 7);
        let err = steam
            .wait_user_stats_received(AppId(480), steam_id, 77, Duration::from_millis(50))
            .unwrap_err();
        assert!(matches!(err, Error::Steam(2, "loading stats")));
    }

    #[test]
    fn drop_releases_user_before_pipe() {
        FAKE_STATE.with(|slot| *slot.borrow_mut() = Some(base_fake_state()));
        let (_harness, steam) = FakeHarness::build(PathBuf::from("C:\\Steam"), AppId(480), 11, 22);
        drop(steam);
        with_fake(|state| {
            assert_eq!(
                state.lifecycle_log,
                ["release_user:11:22", "release_pipe:11"]
            );
        });
    }
}
