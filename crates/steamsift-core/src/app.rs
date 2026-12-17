//! What the desktop shell calls: setup state, saving credentials, and starting a load.
//! The Tauri layer only forwards these (spec 001: no logic in commands).

use crate::cache::Cache;
use crate::loader::{self, LoadConfig, LoadEvent};
use crate::secrets::{self, Secret};
use crate::sources::family::{self, FamilyToken, parse_token_paste};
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
    pub has_family_token: bool,
    pub family_token_expires_at: Option<i64>,
    pub token_page: &'static str,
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

fn stored_token() -> Option<FamilyToken> {
    secrets::load(Secret::FamilyToken)
        .ok()
        .flatten()
        .and_then(|t| parse_token_paste(&t).ok())
}

pub fn setup_status() -> SetupStatus {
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
    let token = stored_token();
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
        has_family_token: token.is_some(),
        family_token_expires_at: token.and_then(|t| t.expires_at),
        token_page: family::TOKEN_PAGE,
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

/// Saves a pasted token and returns its expiry time.
pub fn save_family_token(paste: &str) -> Result<Option<i64>, String> {
    let token = parse_token_paste(paste).map_err(|e| e.to_string())?;
    if token.is_expired(now()) {
        return Err(
            "This token has already expired. Open the page again and copy a fresh one.".into(),
        );
    }
    secrets::save(Secret::FamilyToken, &token.token).map_err(|e| e.to_string())?;
    Ok(token.expires_at)
}

/// Runs one load, sending events until `Finished`. `data_dir` holds the cache.
pub async fn load(
    data_dir: PathBuf,
    events: mpsc::UnboundedSender<LoadEvent>,
) -> Result<(), String> {
    let steam_dir = find_steam_dir().ok_or("Steam was not found on this computer.")?;
    let account =
        current_account(&steam_dir)?.ok_or("No Steam account has logged in on this computer.")?;
    std::fs::create_dir_all(&data_dir).map_err(|e| e.to_string())?;
    let cache = Cache::open(&data_dir.join("cache.db")).map_err(|e| e.to_string())?;
    let http = ReqwestHttp::new().map_err(|e| e.to_string())?;
    let config = LoadConfig {
        steam_dir,
        account,
        api_key: secrets::load(Secret::ApiKey).ok().flatten(),
        family_token: stored_token(),
        country: COUNTRY.to_owned(),
        now: now(),
    };
    loader::run(Arc::new(Mutex::new(cache)), Arc::new(http), config, events)
        .await
        .map_err(|e| e.to_string())
}
