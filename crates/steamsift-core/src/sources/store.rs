//! Store data through `IStoreBrowseService/GetItems` (no key) and tag names through
//! `IStoreService/GetTagList` (spec 002). Both are undocumented; checked live on 2026-12-11.

use super::{Http, SourceError, check_status, url_with};
use serde::Deserialize;

const GET_ITEMS: &str = "https://api.steampowered.com/IStoreBrowseService/GetItems/v1/";
const GET_TAG_LIST: &str = "https://api.steampowered.com/IStoreService/GetTagList/v1/";
/// A batch of 200 worked, 300 failed on URL length; 100 leaves room (research note).
pub const BATCH_SIZE: usize = 100;

/// One app's store data.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StoreItem {
    pub appid: u32,
    pub name: Option<String>,
    /// All languages.
    pub review_count: Option<u64>,
    pub review_score: Option<u8>,
    pub review_percent: Option<u8>,
    pub review_label: Option<String>,
    pub publishers: Vec<String>,
    pub developers: Vec<String>,
    /// Current price in the requested country; `None` when not for sale or free.
    pub price_cents: Option<u64>,
    pub tag_ids: Vec<u32>,
    pub release_date: Option<i64>,
}

/// Fetches store data for up to [`BATCH_SIZE`] apps. Unknown apps are left out.
pub async fn fetch_items(
    http: &impl Http,
    appids: &[u32],
    country: &str,
) -> Result<Vec<StoreItem>, SourceError> {
    let ids: Vec<_> = appids
        .iter()
        .map(|id| serde_json::json!({ "appid": id }))
        .collect();
    let input = serde_json::json!({
        "ids": ids,
        "context": { "language": "english", "country_code": country },
        "data_request": {
            "include_basic_info": true,
            "include_reviews": true,
            "include_tag_count": 20,
            "include_release": true
        }
    });
    let url = url_with(GET_ITEMS, &[("input_json", &input.to_string())]);
    parse_items(&check_status(http.get(&url).await?)?)
}

/// Parses a `GetItems` response.
pub fn parse_items(body: &str) -> Result<Vec<StoreItem>, SourceError> {
    #[derive(Deserialize)]
    struct Root {
        response: Response,
    }
    #[derive(Deserialize)]
    struct Response {
        #[serde(default)]
        store_items: Vec<Item>,
    }
    #[derive(Deserialize)]
    struct Item {
        #[serde(default)]
        appid: u32,
        success: i32,
        name: Option<String>,
        reviews: Option<Reviews>,
        basic_info: Option<BasicInfo>,
        best_purchase_option: Option<Purchase>,
        #[serde(default)]
        tagids: Vec<u32>,
        release: Option<Release>,
    }
    #[derive(Deserialize)]
    struct Reviews {
        summary_filtered: Option<Summary>,
    }
    #[derive(Deserialize)]
    struct Summary {
        review_count: Option<u64>,
        percent_positive: Option<u8>,
        review_score: Option<u8>,
        review_score_label: Option<String>,
    }
    #[derive(Deserialize)]
    struct BasicInfo {
        #[serde(default)]
        publishers: Vec<Named>,
        #[serde(default)]
        developers: Vec<Named>,
    }
    #[derive(Deserialize)]
    struct Named {
        name: String,
    }
    #[derive(Deserialize)]
    struct Purchase {
        final_price_in_cents: Option<String>,
    }
    #[derive(Deserialize)]
    struct Release {
        steam_release_date: Option<i64>,
    }

    let root: Root = serde_json::from_str(body)?;
    Ok(root
        .response
        .store_items
        .into_iter()
        .filter(|item| item.success == 1 && item.appid != 0)
        .map(|item| {
            let summary = item.reviews.and_then(|r| r.summary_filtered);
            let (publishers, developers) = item
                .basic_info
                .map(|b| {
                    (
                        b.publishers.into_iter().map(|n| n.name).collect(),
                        b.developers.into_iter().map(|n| n.name).collect(),
                    )
                })
                .unwrap_or_default();
            StoreItem {
                appid: item.appid,
                name: item.name.filter(|n| !n.is_empty()),
                review_count: summary.as_ref().and_then(|s| s.review_count),
                review_score: summary
                    .as_ref()
                    .and_then(|s| s.review_score)
                    .filter(|s| *s > 0),
                review_percent: summary.as_ref().and_then(|s| s.percent_positive),
                review_label: summary.and_then(|s| s.review_score_label),
                publishers,
                developers,
                price_cents: item
                    .best_purchase_option
                    .and_then(|p| p.final_price_in_cents)
                    .and_then(|p| p.parse().ok()),
                tag_ids: item.tagids,
                release_date: item.release.and_then(|r| r.steam_release_date),
            }
        })
        .collect())
}

/// Tag ID to English name.
pub async fn fetch_tag_names(http: &impl Http) -> Result<Vec<(u32, String)>, SourceError> {
    let url = url_with(GET_TAG_LIST, &[("language", "english")]);
    parse_tag_names(&check_status(http.get(&url).await?)?)
}

pub fn parse_tag_names(body: &str) -> Result<Vec<(u32, String)>, SourceError> {
    #[derive(Deserialize)]
    struct Root {
        response: Response,
    }
    #[derive(Deserialize)]
    struct Response {
        #[serde(default)]
        tags: Vec<Tag>,
    }
    #[derive(Deserialize)]
    struct Tag {
        tagid: u32,
        name: String,
    }
    let root: Root = serde_json::from_str(body)?;
    Ok(root
        .response
        .tags
        .into_iter()
        .map(|t| (t.tagid, t.name))
        .collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::super::fake::FakeHttp;
    use super::*;

    #[tokio::test]
    async fn parses_recorded_items() {
        let http =
            FakeHttp::default().route("GetItems", 200, &FakeHttp::fixture("store-getitems.json"));
        let items = fetch_items(&http, &[620, 220, 999_999_999], "TR")
            .await
            .unwrap();
        assert_eq!(items.len(), 2, "the unknown app is left out");
        let portal = &items[0];
        assert_eq!(portal.appid, 620);
        assert!(portal.review_count.unwrap() > 100_000);
        assert_eq!(portal.review_score, Some(9));
        assert_eq!(
            portal.review_label.as_deref(),
            Some("Overwhelmingly Positive")
        );
        assert_eq!(portal.publishers, vec!["Valve"]);
        assert!(portal.price_cents.is_some());
        assert!(!portal.tag_ids.is_empty());
        let url = &http.calls.lock().unwrap()[0];
        assert!(url.contains("input_json="));
    }

    #[tokio::test]
    async fn maps_error_statuses() {
        let http = FakeHttp::default().route("GetItems", 429, "");
        assert_eq!(
            fetch_items(&http, &[1], "TR").await,
            Err(SourceError::RateLimited)
        );
        let http = FakeHttp::default().route("GetItems", 502, "");
        assert!(
            fetch_items(&http, &[1], "TR")
                .await
                .unwrap_err()
                .is_transient()
        );
    }

    #[tokio::test]
    async fn parses_tag_names() {
        let http =
            FakeHttp::default().route("GetTagList", 200, &FakeHttp::fixture("store-taglist.json"));
        let tags = fetch_tag_names(&http).await.unwrap();
        assert!(tags.contains(&(19, "Action".to_owned())));
    }
}
