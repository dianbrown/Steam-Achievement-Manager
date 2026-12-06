use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    env,
    ffi::OsString,
    fs,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};

#[path = "library/appinfo.rs"]
mod appinfo;
#[path = "library/owned.rs"]
mod owned;

use appinfo::{AppKind, AppRecord, classify_type};
use owned::{ActiveSteam, OwnershipSource};

const KNOWN_TOOL_IDS: &[u32] = &[228980];

#[derive(Clone, Debug, PartialEq, Eq, serde::Deserialize)]
pub struct Game {
    pub id: u32,
    pub name: String,
}

fn is_known_tool(id: u32) -> bool {
    KNOWN_TOOL_IDS.contains(&id)
}

fn non_empty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.trim().is_empty())
}

fn normalize_path(path: &Path) -> String {
    let text = path.to_string_lossy().replace('/', "\\");
    let trimmed = text.trim_end_matches('\\');
    if trimmed.ends_with(':') {
        format!("{}\\", trimmed.to_ascii_lowercase())
    } else {
        trimmed.to_ascii_lowercase()
    }
}

fn same_path(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    if let (Ok(a), Ok(b)) = (fs::canonicalize(left), fs::canonicalize(right)) {
        return a == b;
    }
    normalize_path(left) == normalize_path(right)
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
        env::var_os("SAL_STEAM_DIR").map(PathBuf::from),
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

fn library_folders(root: &Path) -> Vec<PathBuf> {
    let mut seen = BTreeSet::new();
    let mut libraries = Vec::new();
    let mut push = |path: PathBuf| {
        if seen.insert(normalize_path(&path)) {
            libraries.push(path);
        }
    };
    push(root.join("steamapps"));
    if let Ok(vdf) = fs::read_to_string(root.join("steamapps/libraryfolders.vdf")) {
        for (key, value) in fields(&vdf) {
            if key == "path" || (key.parse::<u32>().is_ok() && Path::new(&value).is_absolute()) {
                push(PathBuf::from(value).join("steamapps"));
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

fn scan_installed(root: &Path) -> (BTreeMap<u32, String>, bool) {
    let mut installed = BTreeMap::new();
    let mut readable = false;
    for path in library_folders(root) {
        let Ok(entries) = fs::read_dir(path) else {
            continue;
        };
        readable = true;
        for entry in entries.flatten() {
            if let Some(game) = read_game(&entry.path()) {
                installed.insert(game.id, game.name);
            }
        }
    }
    (installed, readable)
}

fn resolve_online(
    installed: BTreeMap<u32, String>,
    appinfo: Option<Vec<AppRecord>>,
    steam: &dyn OwnershipSource,
) -> BTreeMap<u32, Game> {
    let mut games = BTreeMap::new();
    let mut seen = HashSet::with_capacity(appinfo.as_ref().map_or(0, Vec::len));

    if let Some(records) = appinfo {
        for record in records {
            if !seen.insert(record.id) {
                continue;
            }
            let installed_name = installed.get(&record.id);
            match record.kind {
                AppKind::Excluded => continue,
                AppKind::Allowed => {
                    if !steam.owns(record.id) {
                        continue;
                    }
                    let name = record
                        .name
                        .or_else(|| installed_name.cloned())
                        .or_else(|| non_empty(steam.app_name(record.id)));
                    if let Some(name) = name {
                        games.insert(
                            record.id,
                            Game {
                                id: record.id,
                                name,
                            },
                        );
                    }
                }
                AppKind::Unknown => {
                    if !steam.owns(record.id) {
                        continue;
                    }
                    let kind = steam
                        .app_type(record.id)
                        .as_deref()
                        .map(classify_type)
                        .unwrap_or(AppKind::Unknown);
                    let keep = match kind {
                        AppKind::Allowed => true,
                        AppKind::Excluded => false,
                        AppKind::Unknown => installed_name.is_some() && !is_known_tool(record.id),
                    };
                    if !keep {
                        continue;
                    }
                    let name = record
                        .name
                        .or_else(|| installed_name.cloned())
                        .or_else(|| non_empty(steam.app_name(record.id)));
                    if let Some(name) = name {
                        games.insert(
                            record.id,
                            Game {
                                id: record.id,
                                name,
                            },
                        );
                    }
                }
            }
        }
    }

    for (id, manifest_name) in installed {
        if seen.contains(&id) || !steam.owns(id) {
            continue;
        }
        let kind = steam
            .app_type(id)
            .as_deref()
            .map(classify_type)
            .unwrap_or(AppKind::Unknown);
        let keep = match kind {
            AppKind::Allowed => true,
            AppKind::Excluded => false,
            AppKind::Unknown => !is_known_tool(id),
        };
        if keep {
            games.insert(
                id,
                Game {
                    id,
                    name: manifest_name,
                },
            );
        }
    }

    games
}

fn resolve_offline(
    installed: BTreeMap<u32, String>,
    appinfo: Option<Vec<AppRecord>>,
) -> BTreeMap<u32, Game> {
    let mut app_kinds = BTreeMap::new();
    if let Some(records) = appinfo {
        for record in records {
            if installed.contains_key(&record.id) {
                app_kinds.entry(record.id).or_insert(record.kind);
            }
        }
    }
    let mut games = BTreeMap::new();
    for (id, manifest_name) in installed {
        let keep = match app_kinds.get(&id).copied().unwrap_or(AppKind::Unknown) {
            AppKind::Allowed => true,
            AppKind::Excluded => false,
            AppKind::Unknown => !is_known_tool(id),
        };
        if keep {
            games.insert(
                id,
                Game {
                    id,
                    name: manifest_name,
                },
            );
        }
    }
    games
}

fn discover_from(root: &Path, steam: Option<&dyn OwnershipSource>) -> Result<Vec<Game>, String> {
    let (installed, readable) = scan_installed(root);
    let appinfo = appinfo::load(root);
    let games = match steam {
        Some(client) => resolve_online(installed, appinfo, client),
        None => resolve_offline(installed, appinfo),
    };
    if !readable && games.is_empty() {
        return Err("Steam's library folders could not be read.".into());
    }
    let mut games: Vec<_> = games.into_values().collect();
    games.sort_by_cached_key(|game| game.name.to_lowercase());
    Ok(games)
}

pub fn steam_dir() -> Option<PathBuf> {
    steam_root(
        sal_steam::steam_install_dir()
            .or_else(registry_path)
            .as_deref(),
    )
    .ok()
}

pub fn discover() -> Result<Vec<Game>, String> {
    let registered = sal_steam::steam_install_dir().or_else(registry_path);
    let root = steam_root(registered.as_deref())?;
    let active = registered
        .as_deref()
        .is_some_and(|dir| same_path(&root, dir))
        && has_active_user();
    let steam = active.then(|| ActiveSteam::connect(&root)).flatten();
    discover_from(&root, steam.as_ref().map(|s| s as &dyn OwnershipSource))
}

#[cfg(test)]
mod tests {
    use super::{appinfo::fixture::build_v29, *};
    use std::cell::RefCell;

    #[derive(Default)]
    struct MockSteam {
        owned: HashSet<u32>,
        types: BTreeMap<u32, String>,
        names: BTreeMap<u32, String>,
        owns_calls: RefCell<Vec<u32>>,
        type_calls: RefCell<Vec<u32>>,
        name_calls: RefCell<Vec<u32>>,
    }

    impl OwnershipSource for MockSteam {
        fn owns(&self, id: u32) -> bool {
            self.owns_calls.borrow_mut().push(id);
            self.owned.contains(&id)
        }

        fn app_type(&self, id: u32) -> Option<String> {
            self.type_calls.borrow_mut().push(id);
            self.types.get(&id).cloned()
        }

        fn app_name(&self, id: u32) -> Option<String> {
            self.name_calls.borrow_mut().push(id);
            self.names.get(&id).cloned()
        }
    }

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

    #[test]
    fn online_filters_types_skips_metadata_ipc_and_checks_installed_ownership() {
        let installed = BTreeMap::from([
            (10, "Owned Installed Game".into()),
            (11, "Other Account Game".into()),
            (228980, "Steamworks Common Redistributables".into()),
            (99, "Installed Missing From AppInfo".into()),
        ]);
        let records = vec![
            AppRecord {
                id: 10,
                kind: AppKind::Allowed,
                name: Some("Owned Installed Game".into()),
            },
            AppRecord {
                id: 11,
                kind: AppKind::Allowed,
                name: Some("Other Account Game".into()),
            },
            AppRecord {
                id: 20,
                kind: AppKind::Allowed,
                name: Some("Owned Demo".into()),
            },
            AppRecord {
                id: 30,
                kind: AppKind::Allowed,
                name: Some("Owned App".into()),
            },
            AppRecord {
                id: 40,
                kind: AppKind::Allowed,
                name: Some("Owned Beta".into()),
            },
            AppRecord {
                id: 228980,
                kind: AppKind::Excluded,
                name: Some("Steamworks Common Redistributables".into()),
            },
            AppRecord {
                id: 50,
                kind: AppKind::Excluded,
                name: Some("Owned DLC".into()),
            },
        ];
        let steam = MockSteam {
            owned: HashSet::from([10, 20, 30, 40, 50, 99, 228980]),
            types: BTreeMap::from([(99, "game".into())]),
            names: BTreeMap::new(),
            ..Default::default()
        };

        let games = resolve_online(installed, Some(records), &steam);
        assert_eq!(
            games.keys().copied().collect::<Vec<_>>(),
            vec![10, 20, 30, 40, 99]
        );
        assert!(!steam.owns_calls.borrow().contains(&50));
        assert!(!steam.owns_calls.borrow().contains(&228980));
        assert_eq!(*steam.type_calls.borrow(), vec![99]);
        assert!(steam.name_calls.borrow().is_empty());
    }

    #[test]
    fn online_falls_back_to_steam_metadata_for_unknown_or_missing_appinfo() {
        let records = vec![
            AppRecord {
                id: 1,
                kind: AppKind::Unknown,
                name: None,
            },
            AppRecord {
                id: 2,
                kind: AppKind::Unknown,
                name: None,
            },
            AppRecord {
                id: 3,
                kind: AppKind::Unknown,
                name: None,
            },
        ];
        let steam = MockSteam {
            owned: HashSet::from([1, 2, 3, 228980, 777]),
            types: BTreeMap::from([
                (1, "Application".into()),
                (2, "Tool".into()),
                (777, "Demo".into()),
                (228980, "Tool".into()),
            ]),
            names: BTreeMap::from([(1, "Aseprite".into()), (2, "SDK".into())]),
            ..Default::default()
        };

        let games = resolve_online(BTreeMap::new(), Some(records), &steam);
        assert_eq!(
            games,
            BTreeMap::from([(
                1,
                Game {
                    id: 1,
                    name: "Aseprite".into(),
                }
            )])
        );

        let installed = BTreeMap::from([
            (777, "Installed Demo".into()),
            (228980, "Steamworks Common Redistributables".into()),
            (888, "Unowned Installed".into()),
        ]);
        let fallback_games = resolve_online(installed, None, &steam);
        assert_eq!(
            fallback_games,
            BTreeMap::from([(
                777,
                Game {
                    id: 777,
                    name: "Installed Demo".into(),
                }
            )])
        );
    }

    #[test]
    fn offline_preserves_installed_fallback_and_hides_known_tools() {
        let installed = BTreeMap::from([
            (100, "Terraria".into()),
            (200, "Custom Tool".into()),
            (228980, "Steamworks Common Redistributables".into()),
        ]);
        let appinfo = vec![
            AppRecord {
                id: 100,
                kind: AppKind::Allowed,
                name: Some("Terraria".into()),
            },
            AppRecord {
                id: 200,
                kind: AppKind::Excluded,
                name: Some("Custom Tool".into()),
            },
        ];
        let with_cache = resolve_offline(installed.clone(), Some(appinfo));
        assert_eq!(
            with_cache,
            BTreeMap::from([(
                100,
                Game {
                    id: 100,
                    name: "Terraria".into(),
                }
            )])
        );

        let without_cache = resolve_offline(installed, None);
        assert_eq!(
            without_cache.keys().copied().collect::<Vec<_>>(),
            vec![100, 200]
        );
    }

    #[test]
    fn discovers_end_to_end_from_steam_directory_online_and_offline() {
        let unique = format!(
            "sal_library_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        );
        let root = env::temp_dir().join(unique);
        let steamapps = root.join("steamapps");
        let appcache = root.join("appcache");
        fs::create_dir_all(&steamapps).unwrap();
        fs::create_dir_all(&appcache).unwrap();

        fs::write(
            steamapps.join("appmanifest_105600.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\"105600\"\n\t\"name\"\t\"Terraria\"\n}\n",
        )
        .unwrap();
        fs::write(
            steamapps.join("appmanifest_228980.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\"228980\"\n\t\"name\"\t\"Steamworks Common Redistributables\"\n}\n",
        )
        .unwrap();
        fs::write(
            steamapps.join("appmanifest_431730.acf"),
            "\"AppState\"\n{\n\t\"appid\"\t\"431730\"\n\t\"name\"\t\"Aseprite\"\n}\n",
        )
        .unwrap();
        fs::write(
            appcache.join("appinfo.vdf"),
            build_v29(&[
                (105600, Some("Game"), Some("Terraria")),
                (
                    228980,
                    Some("Tool"),
                    Some("Steamworks Common Redistributables"),
                ),
                (431730, Some("Application"), Some("Aseprite")),
                (1504980, Some("Demo"), Some("It Takes Two Friend's Pass")),
                (2076040, Some("Beta"), Some("THE FINALS PLAYTEST")),
                (999999, Some("DLC"), Some("Soundtrack")),
            ]),
        )
        .unwrap();

        let offline = discover_from(&root, None).unwrap();
        assert_eq!(
            offline,
            vec![
                Game {
                    id: 431730,
                    name: "Aseprite".into(),
                },
                Game {
                    id: 105600,
                    name: "Terraria".into(),
                },
            ]
        );

        let steam = MockSteam {
            owned: HashSet::from([105600, 1504980, 2076040, 228980, 999999]),
            ..Default::default()
        };
        let online = discover_from(&root, Some(&steam)).unwrap();
        assert_eq!(
            online,
            vec![
                Game {
                    id: 1504980,
                    name: "It Takes Two Friend's Pass".into(),
                },
                Game {
                    id: 105600,
                    name: "Terraria".into(),
                },
                Game {
                    id: 2076040,
                    name: "THE FINALS PLAYTEST".into(),
                },
            ]
        );

        let _ = fs::remove_dir_all(&root);
    }
}
