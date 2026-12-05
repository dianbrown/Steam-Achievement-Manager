use std::collections::{HashMap, HashSet};
use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use thiserror::Error;

use crate::AppId;
use crate::error::Error;
use crate::schema::{AchievementDef, Bounds, Schema, StatDef, StatKind, ValueKind};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StatValue {
    Int(i32),
    Float(f32),
}

impl StatValue {
    pub fn kind(self) -> ValueKind {
        match self {
            StatValue::Int(_) => ValueKind::Int,
            StatValue::Float(_) => ValueKind::Float,
        }
    }
}

impl fmt::Display for StatValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StatValue::Int(v) => v.fmt(f),
            StatValue::Float(v) => v.fmt(f),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AchievementState {
    pub unlocked: bool,
    pub unlock_time: u32,
}

pub trait UserStats {
    fn achievement(&self, id: &str) -> Option<AchievementState>;
    fn stat(&self, id: &str, kind: ValueKind) -> Option<StatValue>;
    fn set_achievement(&mut self, id: &str, unlocked: bool) -> bool;
    fn set_stat(&mut self, id: &str, value: StatValue) -> bool;
    fn store_stats(&mut self) -> bool;
}

#[derive(Debug, Clone, Default)]
pub struct MemoryStats {
    pub achievements: HashMap<String, AchievementState>,
    pub stats: HashMap<String, StatValue>,
    pub rejected: HashSet<String>,
    pub reject_store: bool,
    pub stores: usize,
}

impl UserStats for MemoryStats {
    fn achievement(&self, id: &str) -> Option<AchievementState> {
        self.achievements.get(id).copied()
    }

    fn stat(&self, id: &str, kind: ValueKind) -> Option<StatValue> {
        self.stats.get(id).copied().filter(|v| v.kind() == kind)
    }

    fn set_achievement(&mut self, id: &str, unlocked: bool) -> bool {
        if self.rejected.contains(id) {
            return false;
        }
        let Some(state) = self.achievements.get_mut(id) else {
            return false;
        };
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs() as u32);
        *state = AchievementState {
            unlocked,
            unlock_time: if unlocked { now } else { 0 },
        };
        true
    }

    fn set_stat(&mut self, id: &str, value: StatValue) -> bool {
        if self.rejected.contains(id) {
            return false;
        }
        match self.stats.get_mut(id) {
            Some(slot) if slot.kind() == value.kind() => {
                *slot = value;
                true
            }
            _ => false,
        }
    }

    fn store_stats(&mut self) -> bool {
        self.stores += 1;
        !self.reject_store
    }
}

#[derive(Debug, Clone, PartialEq, Error)]
pub enum EditError {
    #[error("no achievement named {0}")]
    UnknownAchievement(String),
    #[error("no statistic named {0}")]
    UnknownStat(String),
    #[error("{0} is a protected achievement and cannot be changed")]
    ProtectedAchievement(String),
    #[error("{0} is a protected statistic and cannot be changed")]
    ProtectedStat(String),
    #[error("{text:?} is not a valid value for {id}")]
    InvalidValue { id: String, text: String },
    #[error("{id} must be between {min} and {max}")]
    OutOfRange {
        id: String,
        min: StatValue,
        max: StatValue,
    },
    #[error("{id} is increment-only and cannot go below {current}")]
    IncrementOnly { id: String, current: StatValue },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bulk {
    Unlock,
    Lock,
    Invert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CommitReport {
    pub achievements: usize,
    pub stats: usize,
}

const ICON_BASE: &str = "https://cdn.steamstatic.com/steamcommunity/public/images/apps";

#[derive(Debug, Clone, PartialEq)]
pub struct Achievement {
    def: AchievementDef,
    original: AchievementState,
    unlocked: bool,
    icon_urls: [Option<String>; 2],
}

impl Achievement {
    pub fn def(&self) -> &AchievementDef {
        &self.def
    }

    pub fn id(&self) -> &str {
        &self.def.id
    }

    pub fn name(&self) -> &str {
        &self.def.name
    }

    pub fn description(&self) -> &str {
        &self.def.description
    }

    pub fn is_protected(&self) -> bool {
        self.def.is_protected()
    }

    pub fn unlocked(&self) -> bool {
        self.unlocked
    }

    pub fn was_unlocked(&self) -> bool {
        self.original.unlocked
    }

    pub fn unlocked_at(&self) -> Option<SystemTime> {
        (self.original.unlocked && self.original.unlock_time > 0)
            .then(|| UNIX_EPOCH + Duration::from_secs(self.original.unlock_time.into()))
    }

    pub fn is_modified(&self) -> bool {
        self.unlocked != self.original.unlocked
    }

    pub fn icon_url(&self) -> Option<&str> {
        self.icon_urls[usize::from(self.unlocked)].as_deref()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Stat {
    def: StatDef,
    original: StatValue,
    value: StatValue,
}

impl Stat {
    pub fn def(&self) -> &StatDef {
        &self.def
    }

    pub fn id(&self) -> &str {
        &self.def.id
    }

    pub fn display_name(&self) -> &str {
        &self.def.display_name
    }

    pub fn is_protected(&self) -> bool {
        self.def.is_protected() || matches!(self.def.kind, StatKind::AverageRate(_))
    }

    pub fn value(&self) -> StatValue {
        self.value
    }

    pub fn original(&self) -> StatValue {
        self.original
    }

    pub fn is_modified(&self) -> bool {
        !values_equal(self.value, self.original)
    }

    pub fn parse(&self, text: &str) -> Result<StatValue, EditError> {
        let text = text.trim();
        let parsed = match self.def.kind.value_kind() {
            ValueKind::Int => text.parse().ok().map(StatValue::Int),
            ValueKind::Float => text
                .parse::<f32>()
                .ok()
                .filter(|v| v.is_finite())
                .map(StatValue::Float),
        };
        parsed.ok_or_else(|| EditError::InvalidValue {
            id: self.def.id.clone(),
            text: text.to_owned(),
        })
    }

    pub fn check(&self, value: StatValue) -> Result<(), EditError> {
        if values_equal(value, self.original) {
            return Ok(());
        }
        let id = || self.def.id.clone();
        if self.is_protected() {
            return Err(EditError::ProtectedStat(id()));
        }
        let (in_range, decreased, min, max) = match (self.def.kind, value, self.original) {
            (StatKind::Int(b), StatValue::Int(v), StatValue::Int(cur)) => (
                within(&b, v),
                v < cur,
                StatValue::Int(b.min),
                StatValue::Int(b.max),
            ),
            (StatKind::Float(b), StatValue::Float(v), StatValue::Float(cur)) if v.is_finite() => (
                within(&b, v),
                v < cur,
                StatValue::Float(b.min),
                StatValue::Float(b.max),
            ),
            _ => {
                return Err(EditError::InvalidValue {
                    id: id(),
                    text: value.to_string(),
                });
            }
        };
        if !in_range {
            return Err(EditError::OutOfRange { id: id(), min, max });
        }
        if self.def.increment_only && decreased {
            return Err(EditError::IncrementOnly {
                id: id(),
                current: self.original,
            });
        }
        Ok(())
    }
}

fn values_equal(a: StatValue, b: StatValue) -> bool {
    match (a, b) {
        (StatValue::Int(x), StatValue::Int(y)) => x == y,
        (StatValue::Float(x), StatValue::Float(y)) => x == y || (x.is_nan() && y.is_nan()),
        _ => false,
    }
}

fn within<T: PartialOrd>(bounds: &Bounds<T>, value: T) -> bool {
    bounds.min > bounds.max || (bounds.min <= value && value <= bounds.max)
}

#[derive(Debug, Clone, PartialEq)]
pub struct GameStats {
    app: AppId,
    achievements: Vec<Achievement>,
    stats: Vec<Stat>,
}

impl GameStats {
    pub fn read(app: AppId, schema: Schema, source: &(impl UserStats + ?Sized)) -> GameStats {
        let icon_url = |icon: &Option<String>| {
            icon.as_ref()
                .map(|icon| format!("{ICON_BASE}/{}/{icon}", app.0))
        };
        let achievements = schema
            .achievements
            .into_iter()
            .filter(|def| !def.id.is_empty())
            .filter_map(|def| {
                let original = source.achievement(&def.id)?;
                Some(Achievement {
                    icon_urls: [icon_url(&def.icon_locked), icon_url(&def.icon_unlocked)],
                    unlocked: original.unlocked,
                    original,
                    def,
                })
            })
            .collect();
        let stats = schema
            .stats
            .into_iter()
            .filter(|def| !def.id.is_empty())
            .filter_map(|def| {
                let value = source.stat(&def.id, def.kind.value_kind())?;
                Some(Stat {
                    def,
                    original: value,
                    value,
                })
            })
            .collect();
        GameStats {
            app,
            achievements,
            stats,
        }
    }

    pub fn app_id(&self) -> AppId {
        self.app
    }

    pub fn achievements(&self) -> &[Achievement] {
        &self.achievements
    }

    pub fn stats(&self) -> &[Stat] {
        &self.stats
    }

    pub fn achievement(&self, id: &str) -> Option<&Achievement> {
        self.achievements.iter().find(|a| a.def.id == id)
    }

    pub fn stat(&self, id: &str) -> Option<&Stat> {
        self.stats.iter().find(|s| s.def.id == id)
    }

    pub fn set_achievement(&mut self, id: &str, unlocked: bool) -> Result<(), EditError> {
        let achievement = self
            .achievements
            .iter_mut()
            .find(|a| a.def.id == id)
            .ok_or_else(|| EditError::UnknownAchievement(id.to_owned()))?;
        if achievement.def.is_protected() && unlocked != achievement.original.unlocked {
            return Err(EditError::ProtectedAchievement(id.to_owned()));
        }
        achievement.unlocked = unlocked;
        Ok(())
    }

    pub fn bulk(&mut self, op: Bulk, include: impl Fn(&Achievement) -> bool) -> usize {
        let mut changed = 0;
        for achievement in &mut self.achievements {
            if achievement.def.is_protected() || !include(achievement) {
                continue;
            }
            let next = match op {
                Bulk::Unlock => true,
                Bulk::Lock => false,
                Bulk::Invert => !achievement.unlocked,
            };
            if next != achievement.unlocked {
                achievement.unlocked = next;
                changed += 1;
            }
        }
        changed
    }

    pub fn set_stat(&mut self, id: &str, value: StatValue) -> Result<(), EditError> {
        let stat = self
            .stats
            .iter_mut()
            .find(|s| s.def.id == id)
            .ok_or_else(|| EditError::UnknownStat(id.to_owned()))?;
        stat.check(value)?;
        stat.value = value;
        Ok(())
    }

    pub fn set_stat_text(&mut self, id: &str, text: &str) -> Result<(), EditError> {
        let value = self
            .stat(id)
            .ok_or_else(|| EditError::UnknownStat(id.to_owned()))?
            .parse(text)?;
        self.set_stat(id, value)
    }

    pub fn is_dirty(&self) -> bool {
        self.achievements.iter().any(Achievement::is_modified)
            || self.stats.iter().any(Stat::is_modified)
    }

    pub fn revert(&mut self) {
        for achievement in &mut self.achievements {
            achievement.unlocked = achievement.original.unlocked;
        }
        for stat in &mut self.stats {
            stat.value = stat.original;
        }
    }
}

pub(crate) struct StagedCommit {
    pub report: CommitReport,
    achievements: Vec<(usize, bool)>,
    stats: Vec<(usize, StatValue)>,
}

impl GameStats {
    pub(crate) fn stage_and_store(
        &self,
        target: &mut (impl UserStats + ?Sized),
    ) -> Result<StagedCommit, Error> {
        let mut staged = StagedCommit {
            report: CommitReport::default(),
            achievements: Vec::new(),
            stats: Vec::new(),
        };
        for (index, achievement) in self.achievements.iter().enumerate() {
            if !achievement.is_modified() {
                continue;
            }
            if !target.set_achievement(&achievement.def.id, achievement.unlocked) {
                self.rollback_staged(&staged, target);
                return Err(Error::SetRejected(achievement.def.id.clone()));
            }
            staged
                .achievements
                .push((index, achievement.original.unlocked));
            staged.report.achievements += 1;
        }
        for (index, stat) in self.stats.iter().enumerate() {
            if !stat.is_modified() {
                continue;
            }
            if !target.set_stat(&stat.def.id, stat.value) {
                self.rollback_staged(&staged, target);
                return Err(Error::SetRejected(stat.def.id.clone()));
            }
            staged.stats.push((index, stat.original));
            staged.report.stats += 1;
        }
        if staged.report == CommitReport::default() {
            return Ok(staged);
        }
        if !target.store_stats() {
            self.rollback_staged(&staged, target);
            return Err(Error::StoreRejected);
        }
        Ok(staged)
    }

    pub(crate) fn rollback_staged(
        &self,
        staged: &StagedCommit,
        target: &mut (impl UserStats + ?Sized),
    ) {
        for &(index, original) in staged.achievements.iter().rev() {
            let _ = target.set_achievement(&self.achievements[index].def.id, original);
        }
        for &(index, original) in staged.stats.iter().rev() {
            let _ = target.set_stat(&self.stats[index].def.id, original);
        }
    }

    pub(crate) fn accept_committed(
        &mut self,
        staged: &StagedCommit,
        source: &(impl UserStats + ?Sized),
    ) {
        for &(index, _) in &staged.achievements {
            let achievement = &mut self.achievements[index];
            achievement.original =
                source
                    .achievement(&achievement.def.id)
                    .unwrap_or(AchievementState {
                        unlocked: achievement.unlocked,
                        unlock_time: 0,
                    });
            achievement.unlocked = achievement.original.unlocked;
        }
        for &(index, _) in &staged.stats {
            let stat = &mut self.stats[index];
            stat.original = source
                .stat(&stat.def.id, stat.def.kind.value_kind())
                .unwrap_or(stat.value);
            stat.value = stat.original;
        }
    }

    pub fn commit(
        &mut self,
        target: &mut (impl UserStats + ?Sized),
    ) -> Result<CommitReport, Error> {
        let staged = self.stage_and_store(target)?;
        if staged.report != CommitReport::default() {
            self.accept_committed(&staged, target);
        }
        Ok(staged.report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::fixture;

    fn backend() -> MemoryStats {
        let mut stats = MemoryStats::default();
        let state = |unlocked, unlock_time| AchievementState {
            unlocked,
            unlock_time,
        };
        stats.achievements.insert("ACH_WIN".into(), state(false, 0));
        stats
            .achievements
            .insert("ACH_SERVER".into(), state(true, 1_600_000_000));
        stats
            .achievements
            .insert("ACH_TOKEN".into(), state(false, 0));
        stats.stats.insert("NumGames".into(), StatValue::Int(10));
        stats
            .stats
            .insert("FeetTraveled".into(), StatValue::Float(2.5));
        stats.stats.insert("Rank".into(), StatValue::Int(3));
        stats
    }

    fn game(backend: &MemoryStats) -> GameStats {
        let schema = Schema::parse(&fixture::schema_bytes(), AppId(480), "english").unwrap();
        GameStats::read(AppId(480), schema, backend)
    }

    #[test]
    fn reads_current_state_and_skips_unreadable_entries() {
        let stats = game(&backend());
        assert_eq!(stats.achievements().len(), 3);
        let ids: Vec<_> = stats.stats().iter().map(Stat::id).collect();
        assert_eq!(ids, ["NumGames", "FeetTraveled", "Rank"]);
        let server = stats.achievement("ACH_SERVER").unwrap();
        assert!(server.unlocked());
        assert_eq!(
            server.unlocked_at(),
            Some(UNIX_EPOCH + Duration::from_secs(1_600_000_000))
        );
        assert_eq!(
            server.icon_url(),
            Some("https://cdn.steamstatic.com/steamcommunity/public/images/apps/480/srv.jpg")
        );
        let win = stats.achievement("ACH_WIN").unwrap();
        assert!(win.icon_url().unwrap().ends_with("/480/win_gray.jpg"));
        assert!(!stats.is_dirty());
    }

    #[test]
    fn protected_entries_cannot_change() {
        let mut stats = game(&backend());
        assert_eq!(
            stats.set_achievement("ACH_SERVER", false),
            Err(EditError::ProtectedAchievement("ACH_SERVER".into()))
        );
        assert_eq!(stats.set_achievement("ACH_SERVER", true), Ok(()));
        assert_eq!(
            stats.set_stat("Rank", StatValue::Int(9)),
            Err(EditError::ProtectedStat("Rank".into()))
        );
        assert_eq!(stats.bulk(Bulk::Invert, |_| true), 2);
        assert!(stats.achievement("ACH_SERVER").unwrap().unlocked());
        assert!(stats.achievement("ACH_WIN").unwrap().unlocked());
    }

    #[test]
    fn stat_edits_respect_schema_rules() {
        let mut stats = game(&backend());
        assert!(matches!(
            stats.set_stat_text("NumGames", "5"),
            Err(EditError::IncrementOnly { .. })
        ));
        assert!(matches!(
            stats.set_stat_text("NumGames", "1001"),
            Err(EditError::OutOfRange { .. })
        ));
        assert!(matches!(
            stats.set_stat_text("NumGames", "1.5"),
            Err(EditError::InvalidValue { .. })
        ));
        assert!(matches!(
            stats.set_stat_text("FeetTraveled", "NaN"),
            Err(EditError::InvalidValue { .. })
        ));
        assert!(matches!(
            stats.set_stat("FeetTraveled", StatValue::Int(3)),
            Err(EditError::InvalidValue { .. })
        ));
        assert_eq!(stats.set_stat_text("NumGames", " 42 "), Ok(()));
        assert_eq!(stats.set_stat_text("FeetTraveled", "1.25"), Ok(()));
        assert_eq!(stats.stat("NumGames").unwrap().value(), StatValue::Int(42));
        assert!(stats.is_dirty());
        stats.revert();
        assert!(!stats.is_dirty());
    }

    #[test]
    fn commit_writes_only_changes_then_stores() {
        let mut backend = backend();
        let mut stats = game(&backend);
        assert_eq!(stats.commit(&mut backend).unwrap(), CommitReport::default());
        assert_eq!(backend.stores, 0);

        stats.set_achievement("ACH_WIN", true).unwrap();
        stats.set_stat_text("FeetTraveled", "9.5").unwrap();
        let report = stats.commit(&mut backend).unwrap();
        assert_eq!(
            report,
            CommitReport {
                achievements: 1,
                stats: 1
            }
        );
        assert_eq!(backend.stores, 1);
        assert!(backend.achievements["ACH_WIN"].unlocked);
        assert_eq!(backend.stats["FeetTraveled"], StatValue::Float(9.5));
        assert_eq!(backend.stats["NumGames"], StatValue::Int(10));
        assert!(!stats.is_dirty());
        assert!(
            stats
                .achievement("ACH_WIN")
                .unwrap()
                .unlocked_at()
                .is_some()
        );
    }

    #[test]
    fn commit_aborts_on_rejection_without_storing() {
        let mut backend = backend();
        let mut stats = game(&backend);
        backend.rejected.insert("ACH_WIN".into());
        stats.set_achievement("ACH_WIN", true).unwrap();
        assert!(matches!(
            stats.commit(&mut backend),
            Err(Error::SetRejected(id)) if id == "ACH_WIN"
        ));
        assert_eq!(backend.stores, 0);
        assert!(stats.is_dirty());

        backend.rejected.clear();
        backend.reject_store = true;
        assert!(matches!(
            stats.commit(&mut backend),
            Err(Error::StoreRejected)
        ));
        assert!(stats.is_dirty());
        assert!(!backend.achievements["ACH_WIN"].unlocked);
    }

    #[test]
    fn commit_rolls_back_earlier_writes_on_later_rejection() {
        let mut backend = backend();
        let mut stats = game(&backend);
        backend.rejected.insert("FeetTraveled".into());
        stats.set_achievement("ACH_WIN", true).unwrap();
        stats.set_stat_text("FeetTraveled", "9.5").unwrap();
        assert!(matches!(
            stats.commit(&mut backend),
            Err(Error::SetRejected(id)) if id == "FeetTraveled"
        ));
        assert_eq!(backend.stores, 0);
        assert!(!backend.achievements["ACH_WIN"].unlocked);
        assert_eq!(backend.stats["FeetTraveled"], StatValue::Float(2.5));
        assert!(stats.is_dirty());
    }

    #[test]
    fn protects_gs_trusted_server_and_average_rate_stats() {
        let mut backend = backend();
        backend
            .stats
            .insert("AverageSpeed".into(), StatValue::Float(1.5));
        backend.stats.insert("GsStat".into(), StatValue::Int(4));
        backend
            .stats
            .insert("TrustedStat".into(), StatValue::Int(7));
        let mut schema = Schema::parse(&fixture::schema_bytes(), AppId(480), "english").unwrap();
        schema.stats.push(StatDef {
            id: "GsStat".into(),
            display_name: "GS Stat".into(),
            kind: StatKind::Int(Bounds {
                min: 0,
                max: 100,
                max_change: 0,
                default: 0,
            }),
            increment_only: false,
            set_by_trusted_server: false,
            permission: 1,
        });
        schema.stats.push(StatDef {
            id: "TrustedStat".into(),
            display_name: "Trusted Stat".into(),
            kind: StatKind::Int(Bounds {
                min: 0,
                max: 100,
                max_change: 0,
                default: 0,
            }),
            increment_only: false,
            set_by_trusted_server: true,
            permission: 0,
        });
        let mut stats = GameStats::read(AppId(480), schema, &backend);
        assert!(stats.stat("AverageSpeed").unwrap().is_protected());
        assert!(stats.stat("GsStat").unwrap().is_protected());
        assert!(stats.stat("TrustedStat").unwrap().is_protected());
        assert_eq!(
            stats.set_stat("AverageSpeed", StatValue::Float(2.0)),
            Err(EditError::ProtectedStat("AverageSpeed".into()))
        );
        assert_eq!(
            stats.set_stat("GsStat", StatValue::Int(5)),
            Err(EditError::ProtectedStat("GsStat".into()))
        );
        assert_eq!(
            stats.set_stat("TrustedStat", StatValue::Int(8)),
            Err(EditError::ProtectedStat("TrustedStat".into()))
        );
        assert!(!stats.is_dirty());
    }
}
