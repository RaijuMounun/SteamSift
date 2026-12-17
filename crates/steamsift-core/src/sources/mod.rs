//! Network sources (spec 002, section 1). Every source talks HTTP through [`Http`], so tests
//! serve recorded responses and never touch the network.

pub mod achievements;
pub mod family;
pub mod store;

use std::future::Future;

/// A plain HTTP response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

/// The HTTP client used by every source.
pub trait Http: Send + Sync {
    fn get(&self, url: &str) -> impl Future<Output = Result<HttpResponse, SourceError>> + Send;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SourceError {
    #[error("network error: {0}")]
    Network(String),
    #[error("rate limited by Steam (HTTP 429)")]
    RateLimited,
    #[error("Steam refused the credentials (HTTP {0}); the token or key may be expired or wrong")]
    Unauthorized(u16),
    #[error(
        "Steam keeps this profile's game details private, so achievements can't be read. Set \"Game details\" to Public in Steam's privacy settings (steamcommunity.com/my/edit/settings)."
    )]
    PrivateProfile,
    #[error("unexpected HTTP status {0}")]
    Status(u16),
    #[error("unexpected response: {0}")]
    Format(String),
}

impl SourceError {
    /// Worth retrying later with backoff.
    pub fn is_transient(&self) -> bool {
        match self {
            SourceError::Network(_) | SourceError::RateLimited => true,
            SourceError::Status(s) => *s >= 500,
            SourceError::Unauthorized(_) | SourceError::Format(_) | SourceError::PrivateProfile => {
                false
            }
        }
    }
}

impl From<serde_json::Error> for SourceError {
    fn from(e: serde_json::Error) -> Self {
        SourceError::Format(e.to_string())
    }
}

/// Maps common error statuses; returns the body for 2xx.
fn check_status(response: HttpResponse) -> Result<String, SourceError> {
    match response.status {
        200..=299 => Ok(response.body),
        401 | 403 => Err(SourceError::Unauthorized(response.status)),
        429 => Err(SourceError::RateLimited),
        other => Err(SourceError::Status(other)),
    }
}

/// The real client.
#[derive(Debug, Clone)]
pub struct ReqwestHttp {
    client: reqwest::Client,
}

impl ReqwestHttp {
    pub fn new() -> Result<ReqwestHttp, SourceError> {
        let client = reqwest::Client::builder()
            .user_agent(concat!("SteamSift/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|e| SourceError::Network(e.to_string()))?;
        Ok(ReqwestHttp { client })
    }
}

impl Http for ReqwestHttp {
    async fn get(&self, url: &str) -> Result<HttpResponse, SourceError> {
        let response = self
            .client
            .get(url)
            .send()
            .await
            .map_err(|e| SourceError::Network(e.without_url().to_string()))?;
        let status = response.status().as_u16();
        let body = response
            .text()
            .await
            .map_err(|e| SourceError::Network(e.without_url().to_string()))?;
        Ok(HttpResponse { status, body })
    }
}

/// Builds a URL with encoded query parameters.
fn url_with(base: &str, params: &[(&str, &str)]) -> String {
    reqwest::Url::parse_with_params(base, params)
        .map(String::from)
        .unwrap_or_else(|_| base.to_owned())
}

#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use std::sync::Mutex;

    /// Serves canned responses by URL substring and records the URLs asked for.
    #[derive(Debug, Default)]
    pub struct FakeHttp {
        routes: Vec<(String, HttpResponse, std::time::Duration)>,
        pub calls: Mutex<Vec<String>>,
    }

    impl FakeHttp {
        pub fn route(self, contains: &str, status: u16, body: &str) -> Self {
            self.slow_route(contains, status, body, std::time::Duration::ZERO)
        }

        /// A route that answers after `delay` (use with paused tokio time).
        pub fn slow_route(
            mut self,
            contains: &str,
            status: u16,
            body: &str,
            delay: std::time::Duration,
        ) -> Self {
            self.routes.push((
                contains.to_owned(),
                HttpResponse {
                    status,
                    body: body.to_owned(),
                },
                delay,
            ));
            self
        }

        pub fn fixture(name: &str) -> String {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/http")
                .join(name);
            std::fs::read_to_string(path).unwrap_or_default()
        }
    }

    impl Http for FakeHttp {
        async fn get(&self, url: &str) -> Result<HttpResponse, SourceError> {
            if let Ok(mut calls) = self.calls.lock() {
                calls.push(url.to_owned());
            }
            let Some((_, response, delay)) = self
                .routes
                .iter()
                .find(|(contains, _, _)| url.contains(contains.as_str()))
            else {
                return Err(SourceError::Network(format!("no fake route for {url}")));
            };
            if !delay.is_zero() {
                tokio::time::sleep(*delay).await;
            }
            Ok(response.clone())
        }
    }
}
