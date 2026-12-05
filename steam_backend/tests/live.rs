#![cfg(all(windows, target_pointer_width = "64"))]

use std::time::Duration;

use sam_steam::{AppId, FALLBACK_GAMES, GameKind, GameListEntry, Schema, Steam, steam_install_dir};

fn cached_schema_apps() -> Vec<AppId> {
    let dir = steam_install_dir()
        .expect("Steam installed")
        .join("appcache")
        .join("stats");
    let mut apps: Vec<AppId> = std::fs::read_dir(dir)
        .expect("stats cache readable")
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            let id = name
                .strip_prefix("UserGameStatsSchema_")?
                .strip_suffix(".bin")?;
            Some(AppId(id.parse().ok()?))
        })
        .collect();
    apps.sort();
    apps
}

#[test]
#[ignore = "reads the local Steam install"]
fn parses_every_cached_schema() {
    let steam_dir = steam_install_dir().unwrap();
    let apps = cached_schema_apps();
    assert!(!apps.is_empty());
    let mut failures = Vec::new();
    let (mut achievements, mut stats) = (0, 0);
    for app in &apps {
        match Schema::load(&steam_dir, *app, "english") {
            Ok(schema) => {
                achievements += schema.achievements.len();
                stats += schema.stats.len();
            }
            Err(err) => failures.push(format!("{app}: {err}")),
        }
    }
    println!(
        "{} schemas, {} failed, {achievements} achievements, {stats} stats",
        apps.len(),
        failures.len()
    );
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
#[ignore = "talks to the running Steam client without an app id"]
fn picker_session_reads_account_without_writes() {
    let steam = Steam::connect(None).expect("connect to Steam");
    assert!(steam.is_logged_in());
    assert_ne!(steam.steam_id(), 0);
    let language = steam.language();
    let list: Vec<GameListEntry> = cached_schema_apps()
        .into_iter()
        .map(|app_id| GameListEntry {
            app_id,
            kind: GameKind::Normal,
        })
        .chain(FALLBACK_GAMES)
        .collect();
    let games = steam.owned_games(&list);
    println!(
        "language {language}, {} of {} cached apps owned",
        games.len(),
        list.len()
    );
    for game in games.iter().take(5) {
        println!("{} {} {:?}", game.app_id, game.name, game.logo_url);
    }
    assert!(!games.is_empty());
    assert!(games.iter().all(|g| !g.name.is_empty()));
    assert!(matches!(
        {
            let mut steam = steam;
            steam.load_stats(Duration::from_millis(1))
        },
        Err(sam_steam::Error::NoApp)
    ));
}

#[test]
#[ignore = "opens a game session for SAM_LIVE_APP; Steam shows the account as in-game"]
fn game_session_reads_stats_without_writes() {
    let Some(app) = std::env::var("SAM_LIVE_APP")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
    else {
        return;
    };
    let expected_env = app.to_string();
    if std::env::var("SteamAppId").ok().as_deref() != Some(expected_env.as_str()) {
        assert!(matches!(
            Steam::connect(Some(AppId(app))),
            Err(sam_steam::Error::AppIdEnvMismatch { expected, .. }) if expected == AppId(app)
        ));
        let status = std::process::Command::new(std::env::current_exe().expect("test executable"))
            .args([
                "--exact",
                "game_session_reads_stats_without_writes",
                "--ignored",
                "--nocapture",
            ])
            .env("SAM_LIVE_APP", &expected_env)
            .env("SteamAppId", &expected_env)
            .status()
            .expect("spawn game session test");
        assert!(status.success());
        return;
    }
    let mut steam = Steam::connect(Some(AppId(app))).expect("connect to Steam");
    let stats = steam
        .load_stats(Duration::from_secs(10))
        .expect("load stats");
    println!(
        "{} achievements, {} stats",
        stats.achievements().len(),
        stats.stats().len()
    );
    for achievement in stats.achievements().iter().take(5) {
        println!(
            "{} unlocked={} protected={} {:?}",
            achievement.id(),
            achievement.unlocked(),
            achievement.is_protected(),
            achievement.unlocked_at()
        );
    }
    for stat in stats.stats().iter().take(5) {
        println!(
            "{} = {} protected={}",
            stat.id(),
            stat.value(),
            stat.is_protected()
        );
    }
}
