use std::collections::HashSet;

use crate::AppId;

pub const GAME_LIST_URL: &str = "https://gib.me/sam/games.xml";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GameKind {
    Normal,
    Demo,
    Mod,
    Junk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GameListEntry {
    pub app_id: AppId,
    pub kind: GameKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    pub app_id: AppId,
    pub kind: GameKind,
    pub name: String,
    pub logo_url: Option<String>,
}

pub const FALLBACK_GAMES: [GameListEntry; 1] = [GameListEntry {
    app_id: AppId(480),
    kind: GameKind::Normal,
}];

pub fn parse_game_list(xml: &str) -> Vec<GameListEntry> {
    let mut seen = HashSet::new();
    xml.split("<game")
        .skip(1)
        .filter_map(|chunk| {
            let (tag, rest) = chunk.split_once('>')?;
            if tag.ends_with('/') || !(tag.is_empty() || tag.starts_with(char::is_whitespace)) {
                return None;
            }
            let (text, _) = rest.split_once("</game>")?;
            let app_id = AppId(text.trim().parse().ok()?);
            let kind = match attribute(tag, "type") {
                Some("demo") => GameKind::Demo,
                Some("mod") => GameKind::Mod,
                Some("junk") => GameKind::Junk,
                _ => GameKind::Normal,
            };
            Some(GameListEntry { app_id, kind })
        })
        .filter(|entry| seen.insert(entry.app_id))
        .collect()
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!("{name}=\""))? + name.len() + 2;
    let len = tag[start..].find('"')?;
    Some(&tag[start..start + len])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ids_kinds_and_skips_noise() {
        let xml = r#"<?xml version="1.0"?>
<games><game>220</game><game type="junk">480</game><game type="demo">530</game>
<game type="mod"> 17 </game><game>bogus</game><game type="other">9</game><game>220</game><games2>1</games2></games>"#;
        let entries = parse_game_list(xml);
        let expected = [
            (220, GameKind::Normal),
            (480, GameKind::Junk),
            (530, GameKind::Demo),
            (17, GameKind::Mod),
            (9, GameKind::Normal),
        ];
        let actual: Vec<_> = entries.iter().map(|e| (e.app_id.0, e.kind)).collect();
        assert_eq!(actual, expected);
    }
}
