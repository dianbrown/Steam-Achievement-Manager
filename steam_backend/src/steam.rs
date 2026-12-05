use std::ffi::{CStr, CString, c_char, c_void};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::OnceLock;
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
    fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *mut c_void;
    fn SetDllDirectoryW(path: *const u16) -> i32;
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
const LOAD_WITH_ALTERED_SEARCH_PATH: u32 = 0x8;

const STORE_ASSETS: &str = "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps";
const COMMUNITY_IMAGES: &str = "https://cdn.steamstatic.com/steamcommunity/public/images/apps";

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
    .map(PathBuf::from)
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

struct Library {
    create_interface: CreateInterfaceFn,
    get_callback: GetCallbackFn,
    free_last_callback: FreeLastCallbackFn,
}

static LIBRARY: OnceLock<Library> = OnceLock::new();

fn library(steam_dir: &Path) -> Result<&'static Library, Error> {
    if let Some(library) = LIBRARY.get() {
        return Ok(library);
    }
    let path = steam_dir.join("steamclient64.dll");
    let module = unsafe {
        SetDllDirectoryW(wide(steam_dir).as_ptr());
        LoadLibraryExW(
            wide(&path).as_ptr(),
            ptr::null_mut(),
            LOAD_WITH_ALTERED_SEARCH_PATH,
        )
    };
    if module.is_null() {
        let code = unsafe { GetLastError() };
        return Err(Error::LoadLibrary { path, code });
    }
    let export = |name: &'static CStr| {
        let address = unsafe { GetProcAddress(module, name.as_ptr()) };
        if address.is_null() {
            Err(Error::MissingExport(name.to_str().unwrap_or_default()))
        } else {
            Ok(address)
        }
    };
    let library = unsafe {
        Library {
            create_interface: std::mem::transmute::<*mut c_void, CreateInterfaceFn>(export(
                c"CreateInterface",
            )?),
            get_callback: std::mem::transmute::<*mut c_void, GetCallbackFn>(export(
                c"Steam_BGetCallback",
            )?),
            free_last_callback: std::mem::transmute::<*mut c_void, FreeLastCallbackFn>(export(
                c"Steam_FreeLastCallback",
            )?),
        }
    };
    Ok(LIBRARY.get_or_init(|| library))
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
    UserStatsReceived { app: AppId, result: i32 },
    UserStatsStored { app: AppId, result: i32 },
}

fn parse_event(id: i32, data: &[u8]) -> Option<Event> {
    let u64_at = |at: usize| Some(u64::from_le_bytes(data.get(at..at + 8)?.try_into().ok()?));
    let i32_at = |at: usize| Some(i32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let app = AppId((u64_at(0)? & 0xFF_FFFF) as u32);
    match id {
        1101 => Some(Event::UserStatsReceived {
            app,
            result: i32_at(8)?,
        }),
        1102 => Some(Event::UserStatsStored {
            app,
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
    steam_user: Interface,
    user_stats: Interface,
    apps001: Interface,
    apps008: Interface,
}

unsafe impl Send for Steam {}

impl Steam {
    pub fn connect(app: Option<AppId>) -> Result<Steam, Error> {
        let steam_dir = steam_install_dir().ok_or(Error::SteamNotInstalled)?;
        if let Some(app) = app {
            let wanted = app.to_string();
            if std::env::var("SteamAppId").ok().as_deref() != Some(wanted.as_str()) {
                unsafe { std::env::set_var("SteamAppId", wanted) };
            }
        }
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
            steam_user: Interface::NULL,
            user_stats: Interface::NULL,
            apps001: Interface::NULL,
            apps008: Interface::NULL,
        };
        steam.pipe = call!(client, 0, () -> i32);
        if steam.pipe == 0 {
            return Err(Error::CreatePipe);
        }
        steam.user = call!(client, 2, (i32) -> i32, steam.pipe);
        if steam.user == 0 {
            return Err(Error::ConnectUser);
        }
        let (pipe, user) = (steam.pipe, steam.user);
        let utils = Interface::require(
            call!(client, 9, (i32, *const c_char) -> *mut c_void, pipe, STEAM_UTILS.as_ptr()),
            STEAM_UTILS,
        )?;
        if let Some(expected) = app {
            let actual = AppId(call!(utils, 9, () -> u32));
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
        self.drain_events();
        let call = call!(self.user_stats, 15, (u64) -> u64, self.steam_id());
        if call == 0 {
            return Err(Error::RequestStats);
        }
        let result = self.wait_for(timeout, |event| match event {
            Event::UserStatsReceived { app: got, result } if got == app => Some(result),
            _ => None,
        })?;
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
        let report = stats.commit(self)?;
        if report != CommitReport::default() {
            self.wait_stored(app, timeout, "storing stats")?;
        }
        Ok(report)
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

    fn wait_stored(
        &mut self,
        app: AppId,
        timeout: Duration,
        action: &'static str,
    ) -> Result<(), Error> {
        let result = self.wait_for(timeout, |event| match event {
            Event::UserStatsStored { app: got, result } if got == app => Some(result),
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
        mut pick: impl FnMut(Event) -> Option<T>,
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

    fn drain_events(&mut self) -> Vec<Event> {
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
            events.extend(parse_event(message.id, data));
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
        if self.pipe == 0 {
            return;
        }
        if self.user != 0 {
            call!(self.client, 4, (i32, i32) -> (), self.pipe, self.user);
        }
        call!(self.client, 1, (i32) -> u8, self.pipe);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(game_id: u64, result: i32) -> Vec<u8> {
        let mut data = game_id.to_le_bytes().to_vec();
        data.extend_from_slice(&result.to_le_bytes());
        data.extend_from_slice(&[0; 12]);
        data
    }

    #[test]
    fn parses_stats_callbacks_with_windows_packing() {
        let game_id = (1u64 << 56) | 480;
        assert_eq!(
            parse_event(1101, &payload(game_id, 1)),
            Some(Event::UserStatsReceived {
                app: AppId(480),
                result: 1
            })
        );
        assert_eq!(
            parse_event(1102, &payload(480, 8)[..12]),
            Some(Event::UserStatsStored {
                app: AppId(480),
                result: 8
            })
        );
        assert_eq!(parse_event(1102, &payload(480, 1)[..10]), None);
        assert_eq!(parse_event(304, &payload(480, 1)), None);
    }

    #[test]
    fn callback_message_matches_steam_layout() {
        assert_eq!(std::mem::size_of::<CallbackMsg>(), 24);
        assert_eq!(std::mem::offset_of!(CallbackMsg, param), 8);
        assert_eq!(std::mem::offset_of!(CallbackMsg, size), 16);
    }
}
