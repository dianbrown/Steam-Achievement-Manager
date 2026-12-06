use crate::{
    backend::{self, Change, Snapshot},
    library::{self, Game},
};
use serde::Deserialize;
use std::{collections::BTreeMap, env, ffi::OsString, fs, path::PathBuf, sync::Arc};

pub const FIXTURE_FILE: &str = "fixture.json";

#[derive(Clone)]
pub enum Data {
    Steam,
    Fixture(Arc<Fixture>),
}

pub struct Fixture {
    root: PathBuf,
    games: Result<Vec<Game>, String>,
    players: BTreeMap<u32, Snapshot>,
}

#[derive(Deserialize)]
struct Recorded {
    games: Vec<Game>,
    players: BTreeMap<u32, Snapshot>,
}

impl Fixture {
    fn open(root: PathBuf) -> Self {
        let recorded = fs::read(root.join(FIXTURE_FILE))
            .map_err(|error| error.to_string())
            .and_then(|bytes| {
                serde_json::from_slice::<Recorded>(&bytes).map_err(|error| error.to_string())
            });
        match recorded {
            Ok(Recorded { games, players }) => Self {
                root,
                games: Ok(games),
                players,
            },
            Err(error) => Self {
                games: Err(format!(
                    "Could not read the preview fixture in {}. {error}",
                    root.display()
                )),
                root,
                players: BTreeMap::new(),
            },
        }
    }
}

impl Data {
    pub fn chosen() -> Self {
        Self::parse(env::args_os())
    }

    fn parse(args: impl IntoIterator<Item = OsString>) -> Self {
        let mut args = args.into_iter();
        let mut named = None;
        while let Some(arg) = args.next() {
            if arg == "--fixture" {
                named = args.next();
            } else if let Some(value) = arg.to_str().and_then(|arg| arg.strip_prefix("--fixture="))
            {
                named = Some(value.into());
            }
        }
        named
            .filter(|dir| !dir.is_empty())
            .map_or(Self::Steam, |dir| {
                Self::Fixture(Arc::new(Fixture::open(PathBuf::from(dir))))
            })
    }

    pub fn is_fixture(&self) -> bool {
        matches!(self, Self::Fixture(_))
    }

    pub fn games(&self) -> (Result<Vec<Game>, String>, Option<PathBuf>) {
        match self {
            Self::Steam => (library::discover(), library::steam_dir()),
            Self::Fixture(fixture) => (fixture.games.clone(), Some(fixture.root.clone())),
        }
    }

    pub fn load(&self, app: u32) -> Result<Snapshot, String> {
        match self {
            Self::Steam => backend::load(app),
            Self::Fixture(fixture) => fixture
                .players
                .get(&app)
                .cloned()
                .ok_or_else(|| "The preview fixture has no player data for this game.".into()),
        }
    }

    pub fn save(&self, app: u32, account: u64, changes: Vec<Change>) -> Result<(), String> {
        match self {
            Self::Steam => backend::save(app, account, changes),
            Self::Fixture(_) => Err("Preview fixture. Nothing was sent to Steam.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Data, FIXTURE_FILE};
    use crate::backend::{Change, Value};
    use std::{env, ffi::OsString, fs};

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn steam_is_the_default_and_a_fixture_never_reaches_it() {
        assert!(!Data::parse(args(&["sam"])).is_fixture());
        assert!(!Data::parse(args(&["sam", "--fixture="])).is_fixture());
        let root = env::temp_dir().join(format!("sam-fixture-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join(FIXTURE_FILE),
            r#"{"games":[{"id":7,"name":"Seven"}],"players":{"7":{"account":1,"entries":[
                {"key":"win","name":"Win","description":"","protected":false,"value":{"Achievement":true}}]}}}"#,
        )
        .unwrap();
        let flag = format!("--fixture={}", root.display());
        let spaced = root.display().to_string();
        for data in [
            Data::parse(args(&["sam", &flag])),
            Data::parse(args(&["sam", "--fixture", &spaced])),
        ] {
            assert!(data.is_fixture());
            let (games, cache) = data.games();
            assert_eq!(games.unwrap()[0].name, "Seven");
            assert_eq!(cache.as_deref(), Some(root.as_path()));
            let snapshot = data.load(7).unwrap();
            assert_eq!(snapshot.entries[0].value, Value::Achievement(true));
            assert!(data.load(8).is_err());
            let change = Change {
                key: "win".into(),
                original: Value::Achievement(true),
                value: Value::Achievement(false),
            };
            assert!(data.save(7, 1, vec![change]).is_err());
        }
        fs::remove_dir_all(&root).unwrap();
        let broken = Data::parse(args(&["sam", "--fixture", "Z:/missing/sam"]));
        assert!(broken.games().0.is_err());
    }
}
