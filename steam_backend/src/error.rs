use std::path::PathBuf;

use thiserror::Error;

use crate::AppId;
use crate::kv::KvError;

#[derive(Debug, Error)]
pub enum Error {
    #[error("Steam is not installed or its install path could not be found")]
    SteamNotInstalled,
    #[error("the native Steam client is only supported on 64-bit Windows")]
    Unsupported,
    #[error("failed to load {path}: OS error {code}")]
    LoadLibrary { path: PathBuf, code: u32 },
    #[error("steamclient is missing export {0}")]
    MissingExport(&'static str),
    #[error("steamclient does not provide interface {0}")]
    MissingInterface(&'static str),
    #[error("failed to create a Steam pipe; is Steam running?")]
    CreatePipe,
    #[error("failed to connect to the Steam user; is Steam running and logged in?")]
    ConnectUser,
    #[error("Steam reports app {actual} but {expected} was requested")]
    AppIdMismatch { expected: AppId, actual: AppId },
    #[error(
        "process must be launched with SteamAppId={expected} (found {actual})",
        actual = actual.as_deref().unwrap_or("<unset>")
    )]
    AppIdEnvMismatch {
        expected: AppId,
        actual: Option<String>,
    },
    #[error("this Steam session was opened without an app id")]
    NoApp,
    #[error("RequestUserStats was rejected by Steam")]
    RequestStats,
    #[error("timed out waiting for Steam")]
    Timeout,
    #[error(
        "Steam returned result {0} while {1}{hint}",
        hint = if *.0 == 2 { "; this usually means the game is not owned" } else { "" }
    )]
    Steam(i32, &'static str),
    #[error("failed to read stats schema {path}: {source}")]
    SchemaRead {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("stats schema is malformed: {0}")]
    SchemaFormat(#[from] KvError),
    #[error("stats schema has no stats for app {0}")]
    SchemaMissingStats(AppId),
    #[error("game list request failed: {0}")]
    GameList(String),
    #[error("Steam rejected setting {0}")]
    SetRejected(String),
    #[error("Steam rejected StoreStats")]
    StoreRejected,
    #[error("Steam rejected ResetAllStats")]
    ResetRejected,
}
