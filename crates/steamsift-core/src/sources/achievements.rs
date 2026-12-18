//! Achievement progress through `ISteamUserStats/GetPlayerAchievements` (Web API key), one app
//! per call. Used only for games with no local `librarycache` entry (spec 002, tier 3).

use super::{Http, HttpResponse, SourceError, check_status, url_with};
use crate::steam::local::AchievementProgress;
use serde::Deserialize;

const GET_PLAYER_SUMMARIES: &str = "https://api.steampowered.com/ISteamUser/GetPlayerSummaries/v2/";
const GET_OWNED_GAMES: &str = "https://api.steampowered.com/IPlayerService/GetOwnedGames/v1/";
const GET_PLAYER_ACHIEVEMENTS: &str =
    "https://api.steampowered.com/ISteamUserStats/GetPlayerAchievements/v1/";

/// Checks a Web API key with a cheap call. `Ok(false)`: Steam refused it (revoked or wrong).
pub async fn verify_api_key(http: &impl Http, api_key: &str) -> Result<bool, SourceError> {
    let url = url_with(
        GET_PLAYER_SUMMARIES,
        &[("key", api_key), ("steamids", "76561197960435530")],
    );
    match check_status(http.get(&url).await?) {
        Ok(_) => Ok(true),
        Err(SourceError::Unauthorized(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

/// The apps the user owns. The achievements API answers only for these: for a family-shared
/// game it answers 403 "Profile is not public", whatever the privacy settings (checked live
/// 2026-12-18). An answer without a game list means the game details are private.
pub async fn fetch_owned_appids(
    http: &impl Http,
    api_key: &str,
    steamid64: u64,
) -> Result<Vec<u32>, SourceError> {
    #[derive(Deserialize)]
    struct Root {
        response: Response,
    }
    #[derive(Deserialize)]
    struct Response {
        game_count: Option<u32>,
        games: Option<Vec<Game>>,
    }
    #[derive(Deserialize)]
    struct Game {
        appid: u32,
    }
    let steamid = steamid64.to_string();
    let url = url_with(
        GET_OWNED_GAMES,
        &[
            ("key", api_key),
            ("steamid", &steamid),
            ("include_played_free_games", "1"),
        ],
    );
    let root: Root = serde_json::from_str(&check_status(http.get(&url).await?)?)?;
    match root.response {
        Response {
            games: Some(games), ..
        } => Ok(games.into_iter().map(|g| g.appid).collect()),
        // An account that owns nothing has a count but no list.
        Response {
            game_count: Some(_),
            ..
        } => Ok(Vec::new()),
        _ => Err(SourceError::PrivateProfile),
    }
}

/// Progress for one app. `Ok(None)`: the app has no achievements.
pub async fn fetch_progress(
    http: &impl Http,
    api_key: &str,
    steamid64: u64,
    appid: u32,
) -> Result<Option<AchievementProgress>, SourceError> {
    let steamid = steamid64.to_string();
    let appid_text = appid.to_string();
    let url = url_with(
        GET_PLAYER_ACHIEVEMENTS,
        &[
            ("key", api_key),
            ("steamid", &steamid),
            ("appid", &appid_text),
        ],
    );
    let response = http.get(&url).await?;
    // Apps without stats answer 400 with `success: false`; that is a valid "none".
    if response.status == 403 && response.body.contains("not public") {
        return Err(SourceError::PrivateProfile);
    }
    if response.status == 400 {
        return parse_progress(&response.body);
    }
    parse_progress(&check_status(HttpResponse { ..response })?)
}

pub fn parse_progress(body: &str) -> Result<Option<AchievementProgress>, SourceError> {
    #[derive(Deserialize)]
    struct Root {
        playerstats: Stats,
    }
    #[derive(Deserialize)]
    struct Stats {
        #[serde(default)]
        success: bool,
        achievements: Option<Vec<Achievement>>,
        error: Option<String>,
    }
    #[derive(Deserialize)]
    struct Achievement {
        achieved: u8,
    }
    let root: Root = serde_json::from_str(body)?;
    let stats = root.playerstats;
    if !stats.success {
        return match stats.error.as_deref() {
            Some(e) if e.contains("no stats") => Ok(None),
            Some(e) => Err(SourceError::Format(e.to_owned())),
            None => Err(SourceError::Format("unsuccessful response".into())),
        };
    }
    let list = stats.achievements.unwrap_or_default();
    if list.is_empty() {
        return Ok(None);
    }
    let total = u32::try_from(list.len()).unwrap_or(u32::MAX);
    let unlocked =
        u32::try_from(list.iter().filter(|a| a.achieved == 1).count()).unwrap_or(u32::MAX);
    Ok(Some(AchievementProgress { unlocked, total }))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::super::fake::FakeHttp;
    use super::*;

    #[tokio::test]
    async fn counts_unlocked_achievements() {
        let http = FakeHttp::default().route(
            "appid=620",
            200,
            &FakeHttp::fixture("achievements-620.json"),
        );
        let progress = fetch_progress(&http, "KEY", 1, 620).await.unwrap().unwrap();
        assert_eq!(
            progress,
            AchievementProgress {
                unlocked: 2,
                total: 3
            }
        );
    }

    #[tokio::test]
    async fn apps_without_stats_are_none() {
        let http = FakeHttp::default().route(
            "appid=1",
            400,
            &FakeHttp::fixture("achievements-nostats.json"),
        );
        assert_eq!(fetch_progress(&http, "KEY", 1, 1).await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_private_profile_is_unauthorized() {
        let http = FakeHttp::default().route("appid=1", 403, "");
        assert_eq!(
            fetch_progress(&http, "KEY", 1, 1).await,
            Err(SourceError::Unauthorized(403))
        );
    }

    #[tokio::test]
    async fn verifies_keys() {
        let http = FakeHttp::default().route("GetPlayerSummaries", 200, "{}");
        assert_eq!(verify_api_key(&http, "KEY").await, Ok(true));
        let http = FakeHttp::default().route("GetPlayerSummaries", 403, "");
        assert_eq!(verify_api_key(&http, "KEY").await, Ok(false));
    }

    #[tokio::test]
    async fn private_game_details_are_named() {
        let body = r#"{"playerstats":{"error":"Profile is not public","success":false}}"#;
        let http = FakeHttp::default().route("appid=1", 403, body);
        assert_eq!(
            fetch_progress(&http, "KEY", 1, 1).await,
            Err(SourceError::PrivateProfile)
        );
    }

    #[tokio::test]
    async fn lists_owned_games_or_names_private_details() {
        let http =
            FakeHttp::default().route("GetOwnedGames", 200, &FakeHttp::fixture("owned-games.json"));
        assert_eq!(
            fetch_owned_appids(&http, "KEY", 1).await,
            Ok(vec![620, 440])
        );
        let http =
            FakeHttp::default().route("GetOwnedGames", 200, r#"{"response":{"game_count":0}}"#);
        assert_eq!(fetch_owned_appids(&http, "KEY", 1).await, Ok(vec![]));
        let http = FakeHttp::default().route("GetOwnedGames", 200, r#"{"response":{}}"#);
        assert_eq!(
            fetch_owned_appids(&http, "KEY", 1).await,
            Err(SourceError::PrivateProfile)
        );
    }
}
