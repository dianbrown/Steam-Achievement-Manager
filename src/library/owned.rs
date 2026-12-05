use super::Game;
use std::{
    collections::BTreeMap,
    ffi::{c_char, c_void, CStr},
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr,
};

type Interface = *mut c_void;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(path: *const u16, file: usize, flags: u32) -> Interface;
    fn GetProcAddress(module: Interface, name: *const c_char) -> Interface;
    fn FreeLibrary(module: Interface) -> i32;
}

macro_rules! method {
    ($name:ident($($arg:ty),*) -> $ret:ty) => {
        #[cfg(target_arch = "x86")]
        type $name = unsafe extern "thiscall" fn(Interface, $($arg),*) -> $ret;
        #[cfg(not(target_arch = "x86"))]
        type $name = unsafe extern "system" fn(Interface, $($arg),*) -> $ret;
    };
}

method!(CreatePipe() -> i32);
method!(ReleasePipe(i32) -> bool);
method!(ConnectUser(i32) -> i32);
method!(ReleaseUser(i32, i32) -> ());
method!(GetApps(i32, i32, *const c_char) -> Interface);
method!(Subscribed(u32) -> bool);
method!(GetData(u32, *const c_char, *mut u8, i32) -> i32);

#[repr(C)]
struct Client018 {
    create_pipe: CreatePipe,
    release_pipe: ReleasePipe,
    connect_user: ConnectUser,
    create_local_user: Interface,
    release_user: ReleaseUser,
    other_interfaces: [Interface; 10],
    get_apps: GetApps,
}

#[repr(C)]
struct Apps008 {
    other_methods: [Interface; 6],
    subscribed: Subscribed,
}

struct Module(Interface);

impl Drop for Module {
    fn drop(&mut self) {
        unsafe { FreeLibrary(self.0) };
    }
}

struct Session<'a> {
    client: Interface,
    methods: &'a Client018,
    pipe: i32,
    user: i32,
}

impl Drop for Session<'_> {
    fn drop(&mut self) {
        unsafe {
            if self.user != 0 {
                (self.methods.release_user)(self.client, self.pipe, self.user);
            }
            (self.methods.release_pipe)(self.client, self.pipe);
        }
    }
}

fn candidates(mut cache: impl Read + Seek) -> Option<Vec<u32>> {
    let mut bytes = [0; 4];
    cache.read_exact(&mut bytes).ok()?;
    let end = match u32::from_le_bytes(bytes) {
        0x07564429 => {
            cache.seek(SeekFrom::Start(8)).ok()?;
            let mut offset = [0; 8];
            cache.read_exact(&mut offset).ok()?;
            u64::from_le_bytes(offset)
        }
        0x07564428 => {
            let end = cache.seek(SeekFrom::End(0)).ok()?;
            cache.seek(SeekFrom::Start(8)).ok()?;
            end
        }
        _ => return None,
    };
    let mut pos = cache.stream_position().ok()?;
    let mut ids = Vec::new();
    while pos.checked_add(4)? <= end {
        cache.read_exact(&mut bytes).ok()?;
        let id = u32::from_le_bytes(bytes);
        if id == 0 {
            return Some(ids);
        }
        cache.read_exact(&mut bytes).ok()?;
        let size = u32::from_le_bytes(bytes);
        pos = pos.checked_add(8 + u64::from(size))?;
        if size == 0 || pos > end {
            return None;
        }
        cache.seek_relative(i64::from(size)).ok()?;
        ids.push(id);
    }
    None
}

pub(super) fn extend(root: &Path, games: &mut BTreeMap<u32, Game>) -> Option<()> {
    let file = File::open(root.join("appcache/appinfo.vdf")).ok()?;
    let ids = candidates(BufReader::new(file))?;
    let dll = if cfg!(target_pointer_width = "64") {
        "steamclient64.dll"
    } else {
        "steamclient.dll"
    };
    let path = root.join(dll);
    if !path.is_absolute() {
        return None;
    }
    let wide: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let handle = LoadLibraryExW(wide.as_ptr(), 0, 0x1100);
        if handle.is_null() {
            return None;
        }
        let module = Module(handle);
        let factory = GetProcAddress(module.0, c"CreateInterface".as_ptr());
        if factory.is_null() {
            return None;
        }
        let create: unsafe extern "C" fn(*const c_char, *mut i32) -> Interface =
            std::mem::transmute(factory);
        let client = create(c"SteamClient018".as_ptr(), ptr::null_mut());
        if client.is_null() {
            return None;
        }
        let methods = &**(client as *const *const Client018);
        let pipe = (methods.create_pipe)(client);
        if pipe == 0 {
            return None;
        }
        let session = Session {
            client,
            methods,
            pipe,
            user: (methods.connect_user)(client, pipe),
        };
        if session.user == 0 {
            return None;
        }
        let apps =
            |version: &CStr| (methods.get_apps)(client, session.user, pipe, version.as_ptr());
        let ownership = apps(c"STEAMAPPS_INTERFACE_VERSION008");
        let metadata = apps(c"STEAMAPPS_INTERFACE_VERSION001");
        if ownership.is_null() || metadata.is_null() {
            return None;
        }
        let subscribed = (**(ownership as *const *const Apps008)).subscribed;
        let get_data = **(metadata as *const *const GetData);
        for id in ids {
            if games.contains_key(&id) || !subscribed(ownership, id) {
                continue;
            }
            let field = |key: &CStr| {
                let mut buf = [0; 2048];
                let len = get_data(
                    metadata,
                    id,
                    key.as_ptr(),
                    buf.as_mut_ptr(),
                    buf.len() as i32,
                );
                if len <= 0 {
                    return None;
                }
                let text = CStr::from_bytes_until_nul(&buf).ok()?.to_str().ok()?;
                Some(text.to_owned())
            };
            if field(c"type").is_some_and(|kind| kind.eq_ignore_ascii_case("game")) {
                if let Some(name) = field(c"name").filter(|name| !name.trim().is_empty()) {
                    games.insert(id, Game { id, name });
                }
            }
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::candidates;
    use std::io::Cursor;

    #[test]
    fn reads_candidate_ids_only_from_complete_app_records() {
        let mut cache = Vec::new();
        for field in [0x07564429u32, 1, 44, 0, 123, 4, 888, 456, 4, 999, 0] {
            cache.extend(field.to_le_bytes());
        }
        cache.extend(b"string table");
        assert_eq!(candidates(Cursor::new(&cache)), Some(vec![123, 456]));
        assert_eq!(candidates(Cursor::new(&cache[..40])), None);
        cache[32..36].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(candidates(Cursor::new(&cache)), None);
    }
}
