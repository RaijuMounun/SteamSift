//! The family library through `IFamilyGroupsService` (spec 002). Needs the store
//! `webapi_token`, which the user pastes from the token page; a Web API key does not work.
//! See `docs/research/2026-12-07-spike-write-path-and-family.md`.

use super::{Http, SourceError, check_status, url_with};
use base64::Engine;
use serde::Deserialize;

const GET_GROUP: &str =
    "https://api.steampowered.com/IFamilyGroupsService/GetFamilyGroupForUser/v1/";
const GET_APPS: &str = "https://api.steampowered.com/IFamilyGroupsService/GetSharedLibraryApps/v1/";
/// The page the user opens, while logged in, to copy the token JSON.
pub const TOKEN_PAGE: &str = "https://store.steampowered.com/pointssummary/ajaxgetasyncconfig";

/// A family access token.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FamilyToken {
    pub token: String,
    /// Unix seconds, from the token itself when it can be read.
    pub expires_at: Option<i64>,
    /// The SteamID64 the token belongs to, when it can be read.
    pub steamid64: Option<u64>,
}

impl FamilyToken {
    pub fn is_expired(&self, now: i64) -> bool {
        self.expires_at.is_some_and(|exp| exp <= now)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TokenError {
    #[error("this doesn't look like the token page's text; copy the whole page and paste it")]
    NotAToken,
    #[error("the token page says you are not logged in to the Steam store in that browser")]
    NotLoggedIn,
}

/// Reads what the user pasted: the token page's JSON (`{"success":1,"data":{"webapi_token":..}}`),
/// the bare token, or any text that contains the token (a page's source, for example).
pub fn parse_token_paste(text: &str) -> Result<FamilyToken, TokenError> {
    let text = text.trim();
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(text)
        && let Some(t) = json.pointer("/data/webapi_token").and_then(|t| t.as_str())
        && t.is_empty()
    {
        return Err(TokenError::NotLoggedIn);
    }
    let token = find_jwt(text).ok_or(TokenError::NotAToken)?;
    let parts: Vec<_> = token.split('.').collect();
    let claims: Option<serde_json::Value> = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(parts[1].trim_end_matches('='))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok());
    Ok(FamilyToken {
        expires_at: claims.as_ref().and_then(|c| c.get("exp")?.as_i64()),
        steamid64: claims
            .as_ref()
            .and_then(|c| c.get("sub")?.as_str()?.parse().ok()),
        token,
    })
}

/// The first JWT in `text`: three base64url parts, the first one a JSON header (`eyJ`).
fn find_jwt(text: &str) -> Option<String> {
    let is_jwt_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
    text.split(|c: char| !is_jwt_char(c))
        .find(|word| {
            let parts: Vec<_> = word.split('.').collect();
            word.starts_with("eyJ") && parts.len() == 3 && parts.iter().all(|p| !p.is_empty())
        })
        .map(str::to_owned)
}

/// One app in the family library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedApp {
    pub appid: u32,
    pub name: String,
    pub owners: Vec<u64>,
    /// Unix seconds; whose acquisition this is for shared apps is unverified.
    pub acquired_at: Option<i64>,
    pub last_played: Option<i64>,
    pub playtime: Option<u32>,
    /// 1 = game; other values are tools, soundtracks, ...
    pub app_type: u32,
    /// 0 = shared normally.
    pub exclude_reason: u32,
}

impl SharedApp {
    pub fn is_playable_game(&self) -> bool {
        self.app_type == 1 && self.exclude_reason == 0
    }
}

/// The user's family group ID, or `None` when they are in no family.
pub async fn fetch_family_group(
    http: &impl Http,
    token: &FamilyToken,
) -> Result<Option<String>, SourceError> {
    #[derive(Deserialize)]
    struct Root {
        response: Response,
    }
    #[derive(Deserialize)]
    struct Response {
        family_groupid: Option<String>,
        #[serde(default)]
        is_not_member_of_any_group: bool,
    }
    let url = url_with(GET_GROUP, &[("access_token", &token.token)]);
    let root: Root = serde_json::from_str(&check_status(http.get(&url).await?)?)?;
    if root.response.is_not_member_of_any_group {
        return Ok(None);
    }
    Ok(root.response.family_groupid.filter(|g| g != "0"))
}

/// Every app shared in the family, the user's own included.
pub async fn fetch_shared_apps(
    http: &impl Http,
    token: &FamilyToken,
    family_groupid: &str,
    steamid64: u64,
) -> Result<Vec<SharedApp>, SourceError> {
    let steamid = steamid64.to_string();
    let url = url_with(
        GET_APPS,
        &[
            ("access_token", &token.token),
            ("family_groupid", family_groupid),
            ("steamid", &steamid),
            ("include_own", "true"),
            ("include_excluded", "true"),
            ("include_free", "true"),
            ("include_non_games", "false"),
            ("language", "english"),
        ],
    );
    parse_shared_apps(&check_status(http.get(&url).await?)?)
}

pub fn parse_shared_apps(body: &str) -> Result<Vec<SharedApp>, SourceError> {
    #[derive(Deserialize)]
    struct Root {
        response: Response,
    }
    #[derive(Deserialize)]
    struct Response {
        #[serde(default)]
        apps: Vec<App>,
    }
    #[derive(Deserialize)]
    struct App {
        appid: u32,
        #[serde(default)]
        name: String,
        #[serde(default)]
        owner_steamids: Vec<String>,
        rt_time_acquired: Option<i64>,
        rt_last_played: Option<i64>,
        rt_playtime: Option<u32>,
        #[serde(default)]
        app_type: u32,
        #[serde(default)]
        exclude_reason: u32,
    }
    let root: Root = serde_json::from_str(body)?;
    Ok(root
        .response
        .apps
        .into_iter()
        .map(|a| SharedApp {
            appid: a.appid,
            name: a.name,
            owners: a
                .owner_steamids
                .iter()
                .filter_map(|s| s.parse().ok())
                .collect(),
            acquired_at: a.rt_time_acquired.filter(|t| *t > 0),
            last_played: a.rt_last_played.filter(|t| *t > 0),
            playtime: a.rt_playtime,
            app_type: a.app_type,
            exclude_reason: a.exclude_reason,
        })
        .collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::super::fake::FakeHttp;
    use super::*;

    fn jwt(claims: &str) -> String {
        let b = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        format!("{}.{}.sig", b.encode(r#"{"alg":"none"}"#), b.encode(claims))
    }

    #[test]
    fn reads_the_token_page_json_and_claims() {
        let token = jwt(r#"{"sub":"76561197972611407","exp":1800000000}"#);
        let paste = format!(r#"  {{"success":1,"data":{{"webapi_token":"{token}"}}}} "#);
        let parsed = parse_token_paste(&paste).unwrap();
        assert_eq!(parsed.token, token);
        assert_eq!(parsed.expires_at, Some(1_800_000_000));
        assert_eq!(parsed.steamid64, Some(76_561_197_972_611_407));
        assert!(!parsed.is_expired(1_700_000_000));
        assert!(parsed.is_expired(1_800_000_000));
        // A bare token works too.
        assert_eq!(parse_token_paste(&token).unwrap().token, token);
        // So does a page source that contains it.
        let html = format!(r#"<div data-loyalty_webapi_token="&quot;{token}&quot;"></div>"#);
        assert_eq!(parse_token_paste(&html).unwrap().token, token);
    }

    #[test]
    fn rejects_bad_pastes() {
        assert_eq!(parse_token_paste("hello"), Err(TokenError::NotAToken));
        assert_eq!(
            parse_token_paste(r#"{"success":1,"data":{"webapi_token":""}}"#),
            Err(TokenError::NotLoggedIn)
        );
        assert_eq!(parse_token_paste(r#"{"a":1}"#), Err(TokenError::NotAToken));
    }

    #[tokio::test]
    async fn fetches_group_then_apps() {
        let http = FakeHttp::default()
            .route(
                "GetFamilyGroupForUser",
                200,
                &FakeHttp::fixture("family-group.json"),
            )
            .route(
                "GetSharedLibraryApps",
                200,
                &FakeHttp::fixture("family-shared-apps.json"),
            );
        let token = parse_token_paste(&jwt("{}")).unwrap();
        let group = fetch_family_group(&http, &token).await.unwrap().unwrap();
        assert_eq!(group, "9876543210");
        let apps = fetch_shared_apps(&http, &token, &group, 76_561_197_972_611_407)
            .await
            .unwrap();
        assert_eq!(apps.len(), 4);
        assert_eq!(apps[1].owners.len(), 2);
        assert_eq!(apps.iter().filter(|a| a.is_playable_game()).count(), 2);
        let urls = http.calls.lock().unwrap();
        assert!(urls[1].contains("family_groupid=9876543210"));
    }

    #[tokio::test]
    async fn an_expired_token_is_unauthorized() {
        let http = FakeHttp::default().route("GetFamilyGroupForUser", 401, "");
        let token = parse_token_paste(&jwt("{}")).unwrap();
        assert_eq!(
            fetch_family_group(&http, &token).await,
            Err(SourceError::Unauthorized(401))
        );
    }
}
