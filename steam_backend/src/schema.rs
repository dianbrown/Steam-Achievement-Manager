use std::path::{Path, PathBuf};

use crate::AppId;
use crate::error::Error;
use crate::kv::{KeyValue, Value};

#[derive(Debug, Clone, PartialEq)]
pub struct Schema {
    pub achievements: Vec<AchievementDef>,
    pub stats: Vec<StatDef>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct AchievementDef {
    pub id: String,
    pub name: String,
    pub description: String,
    pub icon_unlocked: Option<String>,
    pub icon_locked: Option<String>,
    pub hidden: bool,
    pub permission: i32,
}

impl AchievementDef {
    pub fn is_protected(&self) -> bool {
        self.permission != 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Bounds<T> {
    pub min: T,
    pub max: T,
    pub max_change: T,
    pub default: T,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StatKind {
    Int(Bounds<i32>),
    Float(Bounds<f32>),
    AverageRate(Bounds<f32>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValueKind {
    Int,
    Float,
}

impl StatKind {
    pub fn value_kind(&self) -> ValueKind {
        match self {
            StatKind::Int(_) => ValueKind::Int,
            StatKind::Float(_) | StatKind::AverageRate(_) => ValueKind::Float,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct StatDef {
    pub id: String,
    pub display_name: String,
    pub kind: StatKind,
    pub increment_only: bool,
    pub set_by_trusted_server: bool,
    pub permission: i32,
}

impl StatDef {
    pub fn is_protected(&self) -> bool {
        self.permission != 0 || self.set_by_trusted_server
    }

    pub fn has_unknown_permission(&self) -> bool {
        self.permission & !3 != 0
    }
}

pub fn schema_path(steam_dir: &Path, app: AppId) -> PathBuf {
    steam_dir
        .join("appcache")
        .join("stats")
        .join(format!("UserGameStatsSchema_{}.bin", app.0))
}

impl Schema {
    pub fn load(steam_dir: &Path, app: AppId, language: &str) -> Result<Schema, Error> {
        let path = schema_path(steam_dir, app);
        let bytes = std::fs::read(&path).map_err(|source| Error::SchemaRead { path, source })?;
        Schema::parse(&bytes, app, language)
    }

    pub fn parse(bytes: &[u8], app: AppId, language: &str) -> Result<Schema, Error> {
        let root = KeyValue::parse(bytes)?;
        let stats = root
            .path(&[&app.0.to_string(), "stats"])
            .filter(|node| matches!(node.value, Value::Node(_)))
            .ok_or(Error::SchemaMissingStats(app))?;
        let mut schema = Schema {
            achievements: Vec::new(),
            stats: Vec::new(),
        };
        for stat in stats.children() {
            match stat_type(stat) {
                StatType::Int => schema.stats.push(int_stat(stat, language)),
                StatType::Float => schema.stats.push(float_stat(stat, language, false)),
                StatType::AverageRate => schema.stats.push(float_stat(stat, language, true)),
                StatType::Achievements => {
                    let bits = stat
                        .children()
                        .iter()
                        .filter(|child| child.name.eq_ignore_ascii_case("bits"));
                    for bit in bits.flat_map(KeyValue::children) {
                        schema.achievements.push(achievement(bit, language));
                    }
                }
                StatType::Unknown => {}
            }
        }
        Ok(schema)
    }
}

#[derive(Clone, Copy)]
enum StatType {
    Unknown,
    Int,
    Float,
    AverageRate,
    Achievements,
}

impl StatType {
    fn from_raw(raw: i32) -> StatType {
        match raw {
            1 => StatType::Int,
            2 => StatType::Float,
            3 => StatType::AverageRate,
            4 | 5 => StatType::Achievements,
            _ => StatType::Unknown,
        }
    }

    fn from_name(name: &str) -> Option<StatType> {
        let name = name.trim();
        if let Ok(raw) = name.parse::<i32>() {
            return Some(StatType::from_raw(raw));
        }
        Some(match name.to_ascii_lowercase().as_str() {
            "integer" | "int" => StatType::Int,
            "float" => StatType::Float,
            "averagerate" => StatType::AverageRate,
            "achievements" | "groupachievements" => StatType::Achievements,
            _ => return None,
        })
    }
}

fn stat_type(stat: &KeyValue) -> StatType {
    let type_node = stat.get("type");
    let named = type_node
        .filter(|node| matches!(node.value, Value::String(_)))
        .and_then(|node| node.as_string())
        .and_then(|name| StatType::from_name(&name));
    match named {
        Some(StatType::Unknown) | None => {
            let raw = match stat.get("type_int") {
                Some(node) => node.as_i32(),
                None => type_node.and_then(KeyValue::as_i32),
            };
            StatType::from_raw(raw.unwrap_or(0))
        }
        Some(found) => found,
    }
}

fn string(node: &KeyValue, key: &str) -> String {
    node.get(key)
        .and_then(KeyValue::as_string)
        .unwrap_or_default()
}

fn localized(node: Option<&KeyValue>, language: &str, fallback: &str) -> String {
    let pick = |value: Option<String>| value.filter(|s| !s.is_empty());
    node.and_then(|node| {
        pick(node.get(language).and_then(KeyValue::as_string))
            .or_else(|| pick(node.get("english").and_then(KeyValue::as_string)))
            .or_else(|| pick(node.as_string()))
    })
    .unwrap_or_else(|| fallback.to_owned())
}

fn int_stat(stat: &KeyValue, language: &str) -> StatDef {
    let id = string(stat, "name");
    let int = |key, default| stat.get(key).and_then(KeyValue::as_i32).unwrap_or(default);
    StatDef {
        display_name: localized(stat.path(&["display", "name"]), language, &id),
        kind: StatKind::Int(Bounds {
            min: int("min", i32::MIN),
            max: int("max", i32::MAX),
            max_change: int("maxchange", 0),
            default: int("default", 0),
        }),
        increment_only: flag(stat, "incrementonly"),
        set_by_trusted_server: flag(stat, "bSetByTrustedGS"),
        permission: int("permission", 0),
        id,
    }
}

fn float_stat(stat: &KeyValue, language: &str, average_rate: bool) -> StatDef {
    let id = string(stat, "name");
    let float = |key, default| stat.get(key).and_then(KeyValue::as_f32).unwrap_or(default);
    let bounds = Bounds {
        min: float("min", f32::MIN),
        max: float("max", f32::MAX),
        max_change: float("maxchange", 0.0),
        default: float("default", 0.0),
    };
    StatDef {
        display_name: localized(stat.path(&["display", "name"]), language, &id),
        kind: if average_rate {
            StatKind::AverageRate(bounds)
        } else {
            StatKind::Float(bounds)
        },
        increment_only: flag(stat, "incrementonly"),
        set_by_trusted_server: flag(stat, "bSetByTrustedGS"),
        permission: stat
            .get("permission")
            .and_then(KeyValue::as_i32)
            .unwrap_or(0),
        id,
    }
}

fn flag(node: &KeyValue, key: &str) -> bool {
    node.get(key).and_then(KeyValue::as_bool).unwrap_or(false)
}

fn achievement(bit: &KeyValue, language: &str) -> AchievementDef {
    let id = string(bit, "name");
    let display = bit.get("display");
    let mut name = localized(display.and_then(|d| d.get("name")), language, &id);
    let mut description = localized(display.and_then(|d| d.get("desc")), language, "");
    if name.starts_with('#') {
        name = id.clone();
        description.clear();
    }
    let icon = |key| {
        display
            .and_then(|d| d.get(key))
            .and_then(KeyValue::as_string)
            .filter(|s| !s.is_empty())
    };
    let icon_unlocked = icon("icon");
    AchievementDef {
        icon_locked: icon("icon_gray").or_else(|| icon_unlocked.clone()),
        icon_unlocked,
        hidden: display.is_some_and(|d| flag(d, "hidden")),
        permission: bit
            .get("permission")
            .and_then(KeyValue::as_i32)
            .unwrap_or(0),
        name,
        description,
        id,
    }
}

#[cfg(test)]
pub(crate) mod fixture {
    use crate::kv::build::Writer;

    pub fn schema_bytes() -> Vec<u8> {
        Writer::new()
            .open("480")
            .open("stats")
            .open("1")
            .string("type", "ACHIEVEMENTS")
            .open("bits")
            .open("0")
            .string("name", "ACH_WIN")
            .int("permission", 0)
            .open("display")
            .open("name")
            .string("english", "Winner")
            .string("german", "Gewinner")
            .close()
            .open("desc")
            .string("english", "Win a game")
            .close()
            .string("icon", "win.jpg")
            .string("icon_gray", "win_gray.jpg")
            .string("hidden", "0")
            .close()
            .close()
            .open("1")
            .string("name", "ACH_SERVER")
            .int("permission", 1)
            .open("display")
            .open("name")
            .string("english", "Server Only")
            .close()
            .string("icon", "srv.jpg")
            .string("hidden", "1")
            .close()
            .close()
            .open("2")
            .string("name", "ACH_TOKEN")
            .open("display")
            .open("name")
            .string("english", "#UNRESOLVED")
            .close()
            .open("desc")
            .string("english", "hidden text")
            .close()
            .close()
            .close()
            .close()
            .close()
            .open("2")
            .int("type_int", 1)
            .string("name", "NumGames")
            .string("min", "0")
            .string("max", "1000")
            .string("incrementonly", "1")
            .open("display")
            .string("name", "Games Played")
            .close()
            .close()
            .open("3")
            .string("type", "FLOAT")
            .string("name", "FeetTraveled")
            .float("default", 0.0)
            .close()
            .open("4")
            .string("type", "INT")
            .string("name", "Rank")
            .int("permission", 2)
            .close()
            .open("5")
            .string("type", "AVGRATE")
            .int("type_int", 3)
            .string("name", "AverageSpeed")
            .close()
            .open("6")
            .string("type", "SOMETHING_NEW")
            .string("name", "Ignored")
            .close()
            .close()
            .close()
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(language: &str) -> Schema {
        Schema::parse(&fixture::schema_bytes(), AppId(480), language).unwrap()
    }

    #[test]
    fn reads_achievements_with_permissions_and_icons() {
        let schema = parse("english");
        let ids: Vec<_> = schema.achievements.iter().map(|a| a.id.as_str()).collect();
        assert_eq!(ids, ["ACH_WIN", "ACH_SERVER", "ACH_TOKEN"]);
        let win = &schema.achievements[0];
        assert_eq!(win.name, "Winner");
        assert_eq!(win.description, "Win a game");
        assert_eq!(win.icon_unlocked.as_deref(), Some("win.jpg"));
        assert_eq!(win.icon_locked.as_deref(), Some("win_gray.jpg"));
        assert!(!win.is_protected());
        let server = &schema.achievements[1];
        assert!(server.is_protected());
        assert!(server.hidden);
        assert_eq!(server.icon_locked.as_deref(), Some("srv.jpg"));
        let token = &schema.achievements[2];
        assert_eq!(token.name, "ACH_TOKEN");
        assert_eq!(token.description, "");
    }

    #[test]
    fn localizes_with_english_fallback() {
        let schema = parse("german");
        assert_eq!(schema.achievements[0].name, "Gewinner");
        assert_eq!(schema.achievements[0].description, "Win a game");
    }

    #[test]
    fn reads_stats_in_old_and_new_formats() {
        let schema = parse("english");
        assert_eq!(schema.stats.len(), 4);
        let games = &schema.stats[0];
        assert_eq!(games.display_name, "Games Played");
        assert!(games.increment_only);
        assert_eq!(
            games.kind,
            StatKind::Int(Bounds {
                min: 0,
                max: 1000,
                max_change: 0,
                default: 0
            })
        );
        assert_eq!(schema.stats[1].display_name, "FeetTraveled");
        assert_eq!(schema.stats[1].kind.value_kind(), ValueKind::Float);
        assert!(schema.stats[2].is_protected());
        assert!(matches!(schema.stats[3].kind, StatKind::AverageRate(_)));
    }

    #[test]
    fn missing_app_node_is_an_error() {
        let err = Schema::parse(&fixture::schema_bytes(), AppId(440), "english").unwrap_err();
        assert!(matches!(err, Error::SchemaMissingStats(AppId(440))));
    }

    #[test]
    fn protects_all_non_client_permissions_and_trusted_server_stats() {
        let make_stat = |permission, set_by_trusted_server| StatDef {
            id: "S".into(),
            display_name: "S".into(),
            kind: StatKind::Int(Bounds {
                min: 0,
                max: 10,
                max_change: 0,
                default: 0,
            }),
            increment_only: false,
            set_by_trusted_server,
            permission,
        };
        assert!(!make_stat(0, false).is_protected());
        assert!(!make_stat(0, false).has_unknown_permission());
        assert!(make_stat(1, false).is_protected());
        assert!(!make_stat(1, false).has_unknown_permission());
        assert!(make_stat(2, false).is_protected());
        assert!(!make_stat(2, false).has_unknown_permission());
        assert!(make_stat(3, false).is_protected());
        assert!(!make_stat(3, false).has_unknown_permission());
        assert!(make_stat(4, false).is_protected());
        assert!(make_stat(4, false).has_unknown_permission());
        assert!(make_stat(0, true).is_protected());

        let make_ach = |permission| AchievementDef {
            id: "A".into(),
            name: "A".into(),
            description: String::new(),
            icon_unlocked: None,
            icon_locked: None,
            hidden: false,
            permission,
        };
        assert!(!make_ach(0).is_protected());
        assert!(make_ach(1).is_protected());
        assert!(make_ach(2).is_protected());
        assert!(make_ach(4).is_protected());
    }
}
