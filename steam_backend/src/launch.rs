use std::ffi::OsString;
use std::io;
use std::process::Command;

use crate::AppId;

pub const GAME_ARG: &str = "--sal-game";

pub fn game_process(app: AppId) -> io::Result<Command> {
    let mut command = Command::new(std::env::current_exe()?);
    command
        .arg(GAME_ARG)
        .arg(app.to_string())
        .env("SteamAppId", app.to_string());
    Ok(command)
}

pub fn game_from_args(args: impl IntoIterator<Item = OsString>) -> Option<AppId> {
    let mut args = args.into_iter();
    args.by_ref().find(|arg| arg == GAME_ARG)?;
    args.next()?.to_str()?.parse().ok().map(AppId)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn round_trips_the_game_argument() {
        let command = game_process(AppId(480)).unwrap();
        let passed: Vec<OsString> = command.get_args().map(OsString::from).collect();
        let mut argv = args(&["sal.exe"]);
        argv.extend(passed);
        assert_eq!(game_from_args(argv), Some(AppId(480)));
        let env: Vec<_> = command.get_envs().collect();
        assert_eq!(env, [("SteamAppId".as_ref(), Some("480".as_ref()))]);
    }

    #[test]
    fn ignores_missing_or_bad_ids() {
        assert_eq!(game_from_args(args(&["sal.exe"])), None);
        assert_eq!(game_from_args(args(&["sal.exe", GAME_ARG])), None);
        assert_eq!(game_from_args(args(&["sal.exe", GAME_ARG, "abc"])), None);
    }
}
