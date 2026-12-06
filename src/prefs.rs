use crate::look::Look;
use serde::{Deserialize, Serialize};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

const FILE: &str = "settings.json";

#[derive(Default, Serialize, Deserialize)]
struct Preferences {
    #[serde(default)]
    appearance: Option<String>,
}

pub fn folder() -> Option<PathBuf> {
    env::var_os("LOCALAPPDATA")
        .filter(|dir| !dir.is_empty())
        .map(|dir| PathBuf::from(dir).join("Steam Achievement Manager"))
}

pub fn appearance(folder: Option<&Path>) -> Option<Look> {
    let bytes = fs::read(folder?.join(FILE)).ok()?;
    let preferences: Preferences = serde_json::from_slice(&bytes).ok()?;
    Look::named(&preferences.appearance?)
}

pub fn remember(folder: Option<&Path>, look: Look) -> Result<(), String> {
    let folder = folder.ok_or("LOCALAPPDATA is not set.")?;
    let failed = |error: std::io::Error| format!("Could not save the appearance. {error}");
    fs::create_dir_all(folder).map_err(failed)?;
    let preferences = Preferences {
        appearance: Some(look.key().into()),
    };
    let json = serde_json::to_vec_pretty(&preferences).map_err(|error| error.to_string())?;
    let staged = folder.join(format!("{FILE}.tmp"));
    fs::write(&staged, json).map_err(failed)?;
    fs::rename(&staged, folder.join(FILE)).map_err(|error| {
        let _ = fs::remove_file(&staged);
        failed(error)
    })
}

#[cfg(test)]
mod tests {
    use super::{FILE, appearance, remember};
    use crate::look::Look;
    use std::{env, fs, path::PathBuf};

    fn scratch(name: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("sam-prefs-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_first_launch_has_no_saved_appearance() {
        let dir = scratch("first");
        assert_eq!(appearance(Some(&dir)), None);
        assert_eq!(appearance(None), None);
    }

    #[test]
    fn every_look_survives_a_save_and_reload() {
        let dir = scratch("roundtrip");
        for look in Look::ALL {
            remember(Some(&dir), look).unwrap();
            assert_eq!(appearance(Some(&dir)), Some(look));
        }
        assert!(!dir.join(format!("{FILE}.tmp")).exists());
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn damaged_or_unknown_preferences_fall_back_to_nothing() {
        let dir = scratch("damaged");
        fs::create_dir_all(&dir).unwrap();
        for contents in [
            "",
            "not json",
            "[]",
            r#"{"appearance": 7}"#,
            r#"{"appearance": "plaid"}"#,
            r#"{}"#,
        ] {
            fs::write(dir.join(FILE), contents).unwrap();
            assert_eq!(appearance(Some(&dir)), None, "{contents}");
        }
        fs::write(
            dir.join(FILE),
            r#"{"appearance": "Lavender", "later": true}"#,
        )
        .unwrap();
        assert_eq!(appearance(Some(&dir)), Some(Look::Lavender));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unwritable_folder_reports_an_error_instead_of_panicking() {
        let dir = scratch("blocked");
        fs::create_dir_all(dir.parent().unwrap()).unwrap();
        fs::write(&dir, b"a file where the folder should be").unwrap();
        assert!(remember(Some(&dir), Look::Cream).is_err());
        assert!(remember(None, Look::Cream).is_err());
        fs::remove_file(&dir).unwrap();
    }
}
