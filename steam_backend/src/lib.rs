mod error;
mod games;
mod kv;
mod schema;
mod stats;

use std::fmt;

pub use error::Error;
pub use games::{FALLBACK_GAMES, GAME_LIST_URL, Game, GameKind, GameListEntry, parse_game_list};
pub use kv::KvError;
pub use schema::{AchievementDef, Bounds, Schema, StatDef, StatKind, ValueKind, schema_path};
pub use stats::{
    Achievement, AchievementState, Bulk, CommitReport, EditError, GameStats, MemoryStats, Stat,
    StatValue, UserStats,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AppId(pub u32);

impl fmt::Display for AppId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
