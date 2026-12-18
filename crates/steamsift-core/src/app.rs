//! What the desktop shell calls: setup state, saving credentials, and starting a load.
//! The Tauri layer only forwards these (spec 001: no logic in commands).

use crate::cache::{Cache, CacheError};
use crate::loader::{self, LoadConfig, LoadEvent};
use crate::secrets::{self, Secret};
use crate::sources::family::FamilyToken;
use crate::sources::{ReqwestHttp, achievements};
use crate::steam::local::{Account, find_steam_dir, read_accounts};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;

/// Where the user creates a Web API key.
pub const API_KEY_PAGE: &str = "https://steamcommunity.com/dev/apikey";
/// Store country for prices, until there is a setting.
const COUNTRY: &str = "TR";

#[derive(Debug, Clone, Serialize)]
pub struct AccountInfo {
    pub steamid64: String,
    pub persona_name: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct SetupStatus {
    pub steam_dir: Option<String>,
    pub account: Option<AccountInfo>,
    pub has_api_key: bool,
    /// Logged in to Steam in the login window.
    pub steam_login: bool,
    /// When the current access token expires; Steam renews it on the next load.
    pub steam_login_expires_at: Option<i64>,
    pub api_key_page: &'static str,
    /// Problems to show, e.g. "Steam not found".
    pub problems: Vec<String>,
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn current_account(steam_dir: &Path) -> Result<Option<Account>, String> {
    read_accounts(&steam_dir.join("config/loginusers.vdf"))
        .map(|accounts| accounts.into_iter().next())
        .map_err(|e| e.to_string())
}

/// `family_token`: the access token from the login window's session, if any.
pub fn setup_status(family_token: Option<&FamilyToken>) -> SetupStatus {
    let mut problems = Vec::new();
    let steam_dir = find_steam_dir();
    let account = match &steam_dir {
        None => {
            problems.push("Steam was not found on this computer.".to_owned());
            None
        }
        Some(dir) => match current_account(dir) {
            Ok(Some(a)) => Some(a),
            Ok(None) => {
                problems.push("No Steam account has logged in on this computer.".to_owned());
                None
            }
            Err(e) => {
                problems.push(format!("Could not read Steam's account list: {e}"));
                None
            }
        },
    };
    let has_api_key = match secrets::load(Secret::ApiKey) {
        Ok(key) => key.is_some(),
        Err(e) => {
            problems.push(e.to_string());
            false
        }
    };
    SetupStatus {
        steam_dir: steam_dir.map(|d| d.display().to_string()),
        account: account.map(|a| AccountInfo {
            steamid64: a.steamid64.to_string(),
            persona_name: a.persona_name,
        }),
        has_api_key,
        steam_login: family_token.is_some(),
        steam_login_expires_at: family_token.and_then(|t| t.expires_at),
        api_key_page: API_KEY_PAGE,
        problems,
    }
}

/// Checks the key with Steam, then saves it. When Steam can't be reached the key is saved
/// unchecked; a refused key is then reported by the next load.
pub async fn save_api_key(key: &str) -> Result<(), String> {
    let key = key.trim();
    if key.len() != 32 || !key.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err("A Steam Web API key is 32 letters and digits (0-9, A-F).".into());
    }
    let http = ReqwestHttp::new().map_err(|e| e.to_string())?;
    if let Ok(false) = achievements::verify_api_key(&http, key).await {
        return Err(loader::KEY_REFUSED.into());
    }
    secrets::save(Secret::ApiKey, key).map_err(|e| e.to_string())
}

/// Forgets the saved Web API key, so the user can enter a new one.
pub fn delete_api_key() -> Result<(), String> {
    secrets::delete(Secret::ApiKey).map_err(|e| e.to_string())
}

/// Opens the cache. Only a file SQLite calls corrupt or not a database is moved aside and a
/// fresh cache started; any other error (locked, no permission, newer schema) is returned, since
/// the cache also keeps state that can't be fetched again (when each game was first seen).
fn open_cache(data_dir: &Path) -> Result<Cache, CacheError> {
    use rusqlite::ErrorCode;
    let path = data_dir.join("cache.db");
    match Cache::open(&path) {
        Err(CacheError::Sqlite(e))
            if matches!(
                e.sqlite_error_code(),
                Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
            ) =>
        {
            let aside = data_dir.join(format!("cache.db.damaged-{}", now()));
            std::fs::rename(&path, &aside).map_err(CacheError::Io)?;
            for suffix in ["-wal", "-shm"] {
                let _ = std::fs::remove_file(data_dir.join(format!("cache.db{suffix}")));
            }
            Cache::open(&path)
        }
        other => other,
    }
}

/// Whether a token is still good for a few minutes; if not, the caller renews the session.
pub fn token_is_fresh(token: &FamilyToken) -> bool {
    !token.is_expired(now() + 5 * 60)
}

/// Runs one load, sending events until `Finished`. `data_dir` holds the cache.
pub async fn load(
    data_dir: PathBuf,
    family_token: impl Future<Output = Option<FamilyToken>> + Send,
    events: mpsc::UnboundedSender<LoadEvent>,
) -> Result<(), String> {
    let steam_dir = find_steam_dir().ok_or("Steam was not found on this computer.")?;
    let account =
        current_account(&steam_dir)?.ok_or("No Steam account has logged in on this computer.")?;
    std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;
    let cache = open_cache(&data_dir).map_err(|e| e.to_string())?;
    let http = ReqwestHttp::new().map_err(|e| e.to_string())?;
    let config = LoadConfig {
        steam_dir,
        account,
        api_key: secrets::load(Secret::ApiKey).ok().flatten(),
        country: COUNTRY.to_owned(),
        now: now(),
    };
    loader::run(
        Arc::new(Mutex::new(cache)),
        Arc::new(http),
        config,
        family_token,
        events,
    )
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn a_damaged_cache_file_is_moved_aside() {
        let dir = std::env::temp_dir().join(format!("steamsift-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("cache.db"),
            b"this is not a database, just junk bytes",
        )
        .unwrap();
        let cache = open_cache(&dir).unwrap();
        assert!(cache.known_games().unwrap().is_empty());
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        assert!(names.iter().any(|n| n.starts_with("cache.db.damaged-")));
        drop(cache);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
