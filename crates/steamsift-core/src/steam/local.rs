//! Steam's other local files: the Steam folder, accounts, playtime and the achievement cache.
//!
//! Every function takes its paths from the caller, so tests use fixtures (spec 001).

use super::appinfo::Kv;
use super::text_vdf::{TextVdfError, read_text_vdf};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// SteamID64 = this base + 32-bit account ID.
pub const STEAMID64_BASE: u64 = 76_561_197_960_265_728;

/// A Steam account that has logged in on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    pub steamid64: u64,
    pub account_name: String,
    pub persona_name: String,
    /// Unix seconds of the last login.
    pub last_login: i64,
}

impl Account {
    /// The 32-bit ID used for `userdata/<id>`.
    pub fn account_id(&self) -> u32 {
        // The low 32 bits are the account ID by definition of SteamID64.
        (self.steamid64 & 0xFFFF_FFFF) as u32
    }

    /// `userdata/<account id>` under the Steam folder.
    pub fn userdata_dir(&self, steam_dir: &Path) -> PathBuf {
        steam_dir
            .join("userdata")
            .join(self.account_id().to_string())
    }
}

/// The Steam folder from the registry, if Steam is installed.
#[cfg(windows)]
pub fn find_steam_dir() -> Option<PathBuf> {
    let key = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(r"Software\Valve\Steam")
        .ok()?;
    let path: String = key.get_value("SteamPath").ok()?;
    let path = PathBuf::from(path);
    path.is_dir().then_some(path)
}

#[cfg(not(windows))]
pub fn find_steam_dir() -> Option<PathBuf> {
    None
}

/// Accounts from `config/loginusers.vdf`, most recent login first.
pub fn read_accounts(loginusers: &Path) -> Result<Vec<Account>, TextVdfError> {
    let root = read_text_vdf(loginusers)?;
    let mut accounts: Vec<Account> = root
        .get_ci("users")
        .map(Kv::children)
        .unwrap_or_default()
        .iter()
        .filter_map(|(id, user)| {
            let text = |k: &str| {
                user.get_ci(k)
                    .and_then(Kv::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            Some(Account {
                steamid64: id.parse().ok()?,
                account_name: text("AccountName"),
                persona_name: text("PersonaName"),
                last_login: user.get_ci("timestamp").and_then(Kv::as_i64).unwrap_or(0),
            })
        })
        .collect();
    accounts.sort_by_key(|a| std::cmp::Reverse(a.last_login));
    Ok(accounts)
}

/// Playtime from `localconfig.vdf`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct LocalPlaytime {
    pub minutes: Option<u32>,
    /// Unix seconds.
    pub last_played: Option<i64>,
}

/// Playtime per app from `userdata/<id>/config/localconfig.vdf`.
pub fn read_local_playtime(
    localconfig: &Path,
) -> Result<HashMap<u32, LocalPlaytime>, TextVdfError> {
    let root = read_text_vdf(localconfig)?;
    let apps = root
        .path_ci(&["UserLocalConfigStore", "Software", "Valve", "Steam", "apps"])
        .map(Kv::children)
        .unwrap_or_default();
    Ok(apps
        .iter()
        .filter_map(|(appid, app)| {
            let playtime = LocalPlaytime {
                minutes: app
                    .get_ci("Playtime")
                    .and_then(Kv::as_i64)
                    .and_then(|m| u32::try_from(m).ok()),
                last_played: app
                    .get_ci("LastPlayed")
                    .and_then(Kv::as_i64)
                    .filter(|t| *t > 0),
            };
            Some((appid.parse().ok()?, playtime))
        })
        .collect())
}

/// Achievement progress.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AchievementProgress {
    pub unlocked: u32,
    pub total: u32,
}

impl AchievementProgress {
    pub fn is_complete(&self) -> bool {
        self.total > 0 && self.unlocked >= self.total
    }
}

/// Achievement progress from Steam's per-app cache, `userdata/<id>/config/librarycache/<appid>.json`.
/// Returns `None` when the file has no achievements entry. The format is undocumented.
pub fn read_cached_achievements(path: &Path) -> Option<AchievementProgress> {
    let text = std::fs::read_to_string(path).ok()?;
    let entries: Vec<(String, serde_json::Value)> = serde_json::from_str(&text).ok()?;
    let (_, entry) = entries.iter().find(|(kind, _)| kind == "achievements")?;
    let data = entry.get("data").unwrap_or(entry);
    let number = |k: &str| data.get(k)?.as_u64().and_then(|n| u32::try_from(n).ok());
    Some(AchievementProgress {
        unlocked: number("nAchieved")?,
        total: number("nTotal")?,
    })
}

/// Every cached achievement file in `librarycache`, by appid.
pub fn read_all_cached_achievements(library_cache: &Path) -> HashMap<u32, AchievementProgress> {
    let Ok(dir) = std::fs::read_dir(library_cache) else {
        return HashMap::new();
    };
    dir.filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name();
            let appid: u32 = name.to_str()?.strip_suffix(".json")?.parse().ok()?;
            Some((appid, read_cached_achievements(&entry.path())?))
        })
        .collect()
}
