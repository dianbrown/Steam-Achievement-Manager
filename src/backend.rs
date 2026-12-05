use sam_steam::{AppId, GameStats, StatValue, Steam};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Write};
use std::process::Stdio;
use std::time::Duration;
use std::{env, thread};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Value {
    Achievement(bool),
    Integer(i32),
    Float(f32),
}

impl Value {
    pub fn display(&self) -> String {
        match self {
            Self::Achievement(true) => "Unlocked".into(),
            Self::Achievement(false) => "Locked".into(),
            Self::Integer(n) => n.to_string(),
            Self::Float(n) => n.to_string(),
        }
    }

    pub fn parse_stat(&self, text: &str) -> Result<Self, &'static str> {
        match self {
            Self::Integer(_) => text
                .trim()
                .parse()
                .map(Self::Integer)
                .map_err(|_| "Enter a whole number in the 32-bit signed range."),
            Self::Float(_) => text
                .trim()
                .parse::<f32>()
                .ok()
                .filter(|n| n.is_finite())
                .map(Self::Float)
                .ok_or("Enter a finite decimal number."),
            Self::Achievement(_) => Err("This entry is an achievement."),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Entry {
    pub key: String,
    pub name: String,
    pub description: String,
    pub protected: bool,
    pub value: Value,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Change {
    pub original: Value,
    pub key: String,
    pub value: Value,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub account: u64,
    pub entries: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
enum Request {
    Load,
    Save { account: u64, changes: Vec<Change> },
}

#[derive(Serialize, Deserialize)]
enum Reply {
    Loaded(Snapshot),
    Saved,
}

const STEAM_TIMEOUT: Duration = Duration::from_secs(12);
const WORKER_TIMEOUT: Duration = Duration::from_secs(35);
const IPC_LIMIT: usize = 32 * 1024 * 1024;

fn read_message<T: serde::de::DeserializeOwned>(stream: impl BufRead) -> Result<T, String> {
    let mut data = Vec::new();
    stream
        .take(IPC_LIMIT as u64 + 1)
        .read_until(b'\n', &mut data)
        .map_err(message)?;
    if data.len() > IPC_LIMIT {
        return Err("Steam worker message exceeds the size limit.".into());
    }
    serde_json::from_slice(&data).map_err(message)
}

fn message(error: impl std::fmt::Display) -> String {
    error.to_string()
}

fn exchange(app_id: u32, request: Request) -> Result<Reply, String> {
    let data = serde_json::to_vec(&request).map_err(message)?;
    if data.len() >= IPC_LIMIT {
        return Err("Too many edits for a single save.".into());
    }
    let mut child = sam_steam::game_process(AppId(app_id))
        .map_err(message)?
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(message)?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let (finished, reply) = std::sync::mpsc::sync_channel(1);
    thread::spawn(move || {
        let result = (|| {
            input.write_all(&data).map_err(message)?;
            input.write_all(b"\n").map_err(message)?;
            read_message::<Result<Reply, String>>(BufReader::new(output))?
        })();
        let _ = finished.send(result);
    });
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                return reply
                    .recv_timeout(WORKER_TIMEOUT.saturating_sub(started.elapsed()))
                    .map_err(|_| "Steam worker I/O timed out or disconnected.")?;
            }
            Ok(Some(status)) => return Err(format!("Steam worker exited with {status}.")),
            Ok(None) if started.elapsed() < WORKER_TIMEOUT => {
                thread::sleep(Duration::from_millis(25))
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(result
                    .err()
                    .map(message)
                    .unwrap_or_else(|| "Steam worker timed out.".into()));
            }
        }
    }
}

pub fn load(app_id: u32) -> Result<Snapshot, String> {
    match exchange(app_id, Request::Load)? {
        Reply::Loaded(snapshot) => Ok(snapshot),
        Reply::Saved => Err("Unexpected reply while loading Steam data.".into()),
    }
}

pub fn save(app_id: u32, account: u64, changes: Vec<Change>) -> Result<(), String> {
    match exchange(app_id, Request::Save { account, changes })? {
        Reply::Saved => Ok(()),
        Reply::Loaded(_) => Err("Unexpected reply while saving Steam data.".into()),
    }
}

fn entries(stats: &GameStats) -> Vec<Entry> {
    stats
        .achievements()
        .iter()
        .map(|a| Entry {
            key: a.id().into(),
            name: a.name().into(),
            description: a.description().into(),
            protected: a.def().permission != 0,
            value: Value::Achievement(a.unlocked()),
        })
        .chain(stats.stats().iter().map(|s| Entry {
            key: s.id().into(),
            name: s.display_name().into(),
            description: String::new(),
            protected: s.is_protected()
                || s.def().has_unknown_permission()
                || s.def().set_by_trusted_server
                || matches!(s.def().kind, sam_steam::StatKind::AverageRate(_)),
            value: match s.value() {
                StatValue::Int(i) => Value::Integer(i),
                StatValue::Float(f) => Value::Float(f),
            },
        }))
        .collect()
}

fn stage(stats: &mut GameStats, changes: Vec<Change>) -> Result<(), String> {
    let current: std::collections::HashMap<_, _> = entries(stats)
        .into_iter()
        .map(|entry| {
            (
                (
                    matches!(entry.value, Value::Achievement(_)),
                    entry.key.clone(),
                ),
                entry,
            )
        })
        .collect();
    for change in changes {
        let key = &change.key;
        let entry = current
            .get(&(matches!(change.value, Value::Achievement(_)), key.clone()))
            .ok_or_else(|| format!("{key} is no longer available."))?;
        if entry.protected {
            return Err(format!("{key} is protected."));
        }
        if entry.value == change.value {
            continue;
        }
        if entry.value != change.original {
            return Err(format!("{key} changed in Steam since it was loaded."));
        }
        match change.value {
            Value::Achievement(on) => stats.set_achievement(key, on),
            Value::Integer(i) => stats.set_stat(key, StatValue::Int(i)),
            Value::Float(f) => stats.set_stat(key, StatValue::Float(f)),
        }
        .map_err(message)?;
    }
    Ok(())
}

fn gui_save_pipe(handle: std::os::windows::io::RawHandle) -> io::Result<bool> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::{
            Pipes::GetNamedPipeServerProcessId,
            Threading::{
                OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
            },
        },
    };
    let mut pid = 0;
    if unsafe { GetNamedPipeServerProcessId(handle, &mut pid) } == 0 {
        return Ok(false);
    }
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        return Ok(false);
    }
    let mut path = vec![0u16; 32768];
    let mut len = path.len() as u32;
    let ok = unsafe { QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len) };
    unsafe { CloseHandle(process) };
    if ok == 0 || pid == std::process::id() {
        return Ok(false);
    }
    let executable = std::ffi::OsString::from_wide(&path[..len as usize]);
    Ok(std::fs::canonicalize(executable)? == env::current_exe()?.canonicalize()?)
}

fn account(steam: &Steam, app: AppId) -> Result<u64, String> {
    let id = steam.steam_id();
    if id == 0 || !steam.is_logged_in() {
        return Err("Sign in to Steam and reopen this game.".into());
    }
    if !steam.owns(app) {
        return Err("The current Steam account has no subscription for this game.".into());
    }
    Ok(id)
}

fn run_worker(app: AppId) -> Result<Reply, String> {
    if app.0 == 0 || env::var("SteamAppId").ok() != Some(app.to_string()) {
        return Err("Invalid game worker context.".into());
    }
    use std::os::windows::io::AsRawHandle;
    let gui_pipe = gui_save_pipe(io::stdin().as_raw_handle()).unwrap_or(false);
    let request = read_message(io::stdin().lock())?;
    if matches!(request, Request::Save { .. }) && !gui_pipe {
        return Err("Save changes from the SAM editor.".into());
    }
    let mut steam = Steam::connect(Some(app)).map_err(message)?;
    let id = account(&steam, app)?;
    let mut stats = steam.load_stats(STEAM_TIMEOUT).map_err(message)?;
    if account(&steam, app)? != id {
        return Err("The active Steam account changed. Reopen the game.".into());
    }
    match request {
        Request::Load => Ok(Reply::Loaded(Snapshot {
            account: id,
            entries: entries(&stats),
        })),
        Request::Save {
            account: expected,
            changes,
        } => {
            stage(&mut stats, changes)?;
            if id != expected || account(&steam, app)? != expected {
                return Err("The active Steam account changed. Reopen the game.".into());
            }
            steam.commit(&mut stats, STEAM_TIMEOUT).map_err(message)?;
            Ok(Reply::Saved)
        }
    }
}

pub fn worker(app: AppId) {
    let reply = run_worker(app);
    if serde_json::to_writer(io::stdout().lock(), &reply).is_err() {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sam_steam::{Bounds, MemoryStats, Schema, StatDef, StatKind};

    fn fixture(permission: i32) -> (MemoryStats, GameStats) {
        let mut store = MemoryStats::default();
        store.stats.insert("wins".into(), StatValue::Int(4));
        let definition = StatDef {
            id: "wins".into(),
            display_name: "Wins".into(),
            kind: StatKind::Int(Bounds {
                min: 0,
                max: 100,
                max_change: 0,
                default: 0,
            }),
            increment_only: false,
            set_by_trusted_server: false,
            permission,
        };
        let game = GameStats::read(
            AppId(10),
            Schema {
                achievements: vec![],
                stats: vec![definition],
            },
            &store,
        );
        (store, game)
    }

    fn edit(original: i32) -> Vec<Change> {
        vec![Change {
            key: "wins".into(),
            original: Value::Integer(original),
            value: Value::Integer(8),
        }]
    }

    #[test]
    fn fixture_save_checks_baseline_and_permission_before_store() {
        let (mut store, mut game) = fixture(0);
        assert!(stage(&mut game, edit(2)).is_err());
        assert!(!game.is_dirty());
        stage(&mut game, edit(4)).unwrap();
        assert_eq!(store.stores, 0);
        game.commit(&mut store).unwrap();
        assert_eq!(store.stats["wins"], StatValue::Int(8));
        assert_eq!(store.stores, 1);
        let (_, mut protected) = fixture(2);
        assert!(entries(&protected)[0].protected);
        assert!(stage(&mut protected, edit(4)).is_err());
    }

    #[test]
    fn editor_pipe_origin() {
        use std::os::windows::io::AsRawHandle;
        const CHILD: &str = "SAM_TEST_PIPE_ORIGIN";
        if env::var_os(CHILD).is_some() {
            assert!(gui_save_pipe(io::stdin().as_raw_handle()).unwrap());
            return;
        }
        let mut child = std::process::Command::new(env::current_exe().unwrap())
            .args(["--exact", "backend::tests::editor_pipe_origin"])
            .env(CHILD, "1")
            .stdin(Stdio::piped())
            .spawn()
            .unwrap();
        let _writer = child.stdin.take().unwrap();
        assert!(child.wait().unwrap().success());
    }
}
