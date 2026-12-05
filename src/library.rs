use std::{
    collections::{BTreeMap, BTreeSet},
    env, fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Game {
    pub id: u32,
    pub name: String,
}

fn registry_path() -> Option<PathBuf> {
    let output = Command::new(
        env::var_os("SystemRoot")
            .map(PathBuf::from)?
            .join("System32/reg.exe"),
    )
    .args([
        "query",
        r"HKCU\Software\Valve\Steam",
        "/v",
        "SteamPath",
        "/z",
    ])
    .creation_flags(0x08000000)
    .output()
    .ok()?;
    if !output.status.success() {
        return None;
    }
    let path = String::from_utf8(output.stdout).ok()?;
    let (_, path) = path.split_once("(1)")?;
    Some(PathBuf::from(path.trim()))
}

fn steam_root() -> Result<PathBuf, String> {
    let default = env::var_os("ProgramFiles(x86)").map(|dir| PathBuf::from(dir).join("Steam"));
    [
        env::var_os("SAM_STEAM_DIR").map(PathBuf::from),
        registry_path(),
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
    for path in library_folders(&steam_root()?) {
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
    if !readable {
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
