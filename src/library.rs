use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    ffi::OsString,
    fs,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};

#[path = "library/owned.rs"]
mod owned;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    pub id: u32,
    pub name: String,
}

fn registry_value(subkey: &str, value: &str, kind: u32, data: &mut [u16]) -> bool {
    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn RegGetValueW(
            key: isize,
            subkey: *const u16,
            value: *const u16,
            flags: u32,
            kind: *mut u32,
            data: *mut u16,
            size: *mut u32,
        ) -> i32;
    }
    const HKEY_CURRENT_USER: isize = 0x80000001u32 as i32 as isize;
    let subkey: Vec<_> = subkey.encode_utf16().chain(Some(0)).collect();
    let value: Vec<_> = value.encode_utf16().chain(Some(0)).collect();
    let mut size = std::mem::size_of_val(data) as u32;
    unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            subkey.as_ptr(),
            value.as_ptr(),
            kind,
            std::ptr::null_mut(),
            data.as_mut_ptr(),
            &mut size,
        ) == 0
    }
}

fn has_active_user() -> bool {
    let mut user = [0u16; 2];
    registry_value(
        r"Software\Valve\Steam\ActiveProcess",
        "ActiveUser",
        0x10,
        &mut user,
    ) && user != [0, 0]
}

fn registry_path() -> Option<PathBuf> {
    let mut data = vec![0u16; 32768];
    if !registry_value(r"Software\Valve\Steam", "SteamPath", 2, &mut data) {
        return None;
    }
    let end = data.iter().position(|v| *v == 0)?;
    Some(PathBuf::from(OsString::from_wide(&data[..end])))
}

fn steam_root(registered: Option<&Path>) -> Result<PathBuf, String> {
    let default = env::var_os("ProgramFiles(x86)").map(|dir| PathBuf::from(dir).join("Steam"));
    [
        env::var_os("SAM_STEAM_DIR").map(PathBuf::from),
        registered.map(Path::to_owned),
        default,
    ]
    .into_iter()
    .flatten()
    .find(|path| path.join("steamapps").is_dir())
    .ok_or_else(|| "Steam's library folder could not be found. Open Steam, then refresh.".into())
}

fn quoted(line: &str) -> Option<(String, &str)> {
    let line = line.trim_start().strip_prefix('"')?;
    let mut chars = line.char_indices();
    let mut value = String::new();
    while let Some((index, ch)) = chars.next() {
        match ch {
            '"' => return Some((value, &line[index + 1..])),
            '\\' => match chars.next()?.1 {
                c @ ('\\' | '"') => value.push(c),
                c => {
                    value.push('\\');
                    value.push(c);
                }
            },
            c => value.push(c),
        }
    }
    None
}

fn fields(text: &str) -> impl Iterator<Item = (String, String)> + '_ {
    text.lines().filter_map(|line| {
        let (key, rest) = quoted(line)?;
        Some((key, quoted(rest)?.0))
    })
}

fn library_folders(root: &Path) -> BTreeSet<PathBuf> {
    let mut libraries = BTreeSet::from([root.join("steamapps")]);
    if let Ok(vdf) = fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
        for (key, value) in fields(&vdf) {
            if key == "path" || (key.parse::<u32>().is_ok() && Path::new(&value).is_absolute()) {
                libraries.insert(PathBuf::from(value).join("steamapps"));
            }
        }
    }
    libraries
}

fn read_game(path: &Path) -> Option<Game> {
    let id = path
        .file_stem()?
        .to_str()?
        .strip_prefix("appmanifest_")?
        .parse::<u32>()
        .ok()?;
    if id == 0 || path.extension()?.to_str()? != "acf" {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    let mut name = None;
    let mut app_id = None;
    for (key, value) in fields(&text) {
        match key.as_str() {
            "appid" => app_id = value.parse::<u32>().ok(),
            "name" if !value.trim().is_empty() => name = Some(value),
            _ => {}
        }
        if name.is_some() && app_id == Some(id) {
            return Some(Game { id, name: name? });
        }
    }
    None
}

pub fn discover() -> Result<Vec<Game>, String> {
    let mut games = BTreeMap::new();
    let mut readable = false;
    let registered = registry_path();
    let root = steam_root(registered.as_deref())?;
    for path in library_folders(&root) {
        let Ok(entries) = fs::read_dir(path) else {
            continue;
        };
        readable = true;
        for entry in entries.flatten() {
            if let Some(game) = read_game(&entry.path()) {
                games.insert(game.id, game);
            }
        }
    }
    if registered.as_ref() == Some(&root) && has_active_user() {
        owned::extend(&root, &mut games);
    }
    if !readable && games.is_empty() {
        return Err("Steam's library folders could not be read.".into());
    }
    let mut games: Vec<_> = games.into_values().collect();
    games.sort_by_cached_key(|game| game.name.to_lowercase());
    Ok(games)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_escaped_names_and_windows_paths() {
        let text = r#""name" "A \"Game\""
        "path" "D:\\Steam Library"
        "apps"
        {"#;
        assert_eq!(
            fields(text).collect::<Vec<_>>(),
            [
                ("name".into(), "A \"Game\"".into()),
                ("path".into(), r"D:\Steam Library".into()),
            ]
        );
    }
}
