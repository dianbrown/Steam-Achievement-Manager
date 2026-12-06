use super::same_path;
use sal_steam::{AppId, Steam};
use std::path::Path;

pub(super) trait OwnershipSource {
    fn owns(&self, id: u32) -> bool;
    fn app_type(&self, id: u32) -> Option<String>;
    fn app_name(&self, id: u32) -> Option<String>;
}

pub(super) struct ActiveSteam(Steam);

impl ActiveSteam {
    pub(super) fn connect(root: &Path) -> Option<Self> {
        let steam = Steam::connect(None).ok()?;
        if !same_path(root, steam.steam_dir()) || !steam.is_logged_in() || steam.steam_id() == 0 {
            return None;
        }
        Some(Self(steam))
    }
}

impl OwnershipSource for ActiveSteam {
    fn owns(&self, id: u32) -> bool {
        self.0.owns(AppId(id))
    }

    fn app_type(&self, id: u32) -> Option<String> {
        self.0.app_data(AppId(id), "type")
    }

    fn app_name(&self, id: u32) -> Option<String> {
        self.0.app_name(AppId(id))
    }
}
