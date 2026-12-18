//! The loading pipeline (spec 002, section 4).
//!
//! Every source runs as its own task. Each task stores its fields in the cache and reports what
//! changed. A batcher forwards changes to the UI at most every [`FLUSH_EVERY`], so the UI fills
//! in field by field and a slow or failing source never holds up another one.

use crate::cache::{Cache, CacheError, Field, FieldValue, Source};
use crate::sources::achievements;
use crate::sources::family::{self, FamilyToken};
use crate::sources::store::{self, BATCH_SIZE};
use crate::sources::{Http, SourceError};
use crate::steam::appinfo::{app_meta, read_appinfo, review_label};
use crate::steam::local::{
    Account, AchievementProgress, read_all_cached_achievements, read_local_playtime,
};
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;

/// How often changes are sent to the UI.
pub const FLUSH_EVERY: Duration = Duration::from_millis(50);
const DAY: i64 = 24 * 60 * 60;
const STORE_TTL: i64 = 7 * DAY;
const TAGS_TTL: i64 = 7 * DAY;
const ACHIEVEMENTS_TTL: i64 = DAY;
const STORE_PARALLEL: usize = 2;
const ACHIEVEMENTS_PARALLEL: usize = 4;
const RETRIES: u32 = 3;
/// Shown when Steam refuses the Web API key.
pub const KEY_REFUSED: &str = "Steam refused the Web API key. Create a new one at steamcommunity.com/dev/apikey and save it again.";

/// What the loader needs. Paths come from the caller (spec 001).
#[derive(Clone)]
pub struct LoadConfig {
    pub steam_dir: PathBuf,
    pub account: Account,
    pub api_key: Option<String>,
    /// Store country for prices, e.g. `TR`.
    pub country: String,
    /// Unix seconds.
    pub now: i64,
}

/// Leaves the API key out, so a logged config never shows it.
impl std::fmt::Debug for LoadConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LoadConfig")
            .field("steam_dir", &self.steam_dir)
            .field("account", &self.account)
            .field("api_key", &self.api_key.as_ref().map(|_| "<hidden>"))
            .field("country", &self.country)
            .field("now", &self.now)
            .finish()
    }
}

/// A source's state, for the debug view and notices.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum SourceState {
    Running,
    Done { updated: usize },
    Skipped { reason: String },
    Failed { error: String },
}

/// What the UI receives.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LoadEvent {
    /// The set of games to show (from the cache first, then from the family list).
    Games {
        appids: Vec<u32>,
    },
    /// Field values that changed.
    Fields {
        values: Vec<FieldValue>,
    },
    /// Tag ID to name.
    TagNames {
        tags: HashMap<u32, String>,
    },
    Status {
        source: String,
        state: SourceState,
    },
    /// Every source has finished.
    Finished,
}

#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    #[error(transparent)]
    Cache(#[from] CacheError),
}

type SharedCache = Arc<Mutex<Cache>>;

/// Shared state of one load.
struct Ctx<H> {
    cache: SharedCache,
    http: Arc<H>,
    config: LoadConfig,
    raw: mpsc::UnboundedSender<LoadEvent>,
}

impl<H> Ctx<H> {
    /// Stores values and reports the ones that changed.
    fn store(&self, values: Vec<FieldValue>) -> Result<usize, CacheError> {
        let stored = lock(&self.cache).put(&values)?;
        let n = stored.len();
        if n > 0 {
            let _ = self.raw.send(LoadEvent::Fields { values: stored });
        }
        Ok(n)
    }

    fn status(&self, source: &str, state: SourceState) {
        let _ = self.raw.send(LoadEvent::Status {
            source: source.to_owned(),
            state,
        });
    }

    fn value(&self, appid: u32, field: Field, value: Value, source: Source) -> FieldValue {
        FieldValue {
            appid,
            field,
            value,
            source,
            fetched_at: self.config.now,
        }
    }
}

fn lock(cache: &SharedCache) -> std::sync::MutexGuard<'_, Cache> {
    // A panic while holding the lock leaves SQLite consistent (every write is a transaction).
    cache
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Runs one full load and sends events to `events` until [`LoadEvent::Finished`].
///
/// `family_token` is awaited only by the family source, after the cache and the local files are
/// already on their way, so renewing an expired Steam session delays nothing else.
pub async fn run<H: Http + 'static>(
    cache: SharedCache,
    http: Arc<H>,
    config: LoadConfig,
    family_token: impl Future<Output = Option<FamilyToken>> + Send,
    events: mpsc::UnboundedSender<LoadEvent>,
) -> Result<(), LoadError> {
    let (raw_tx, raw_rx) = mpsc::unbounded_channel();
    let batcher = tokio::spawn(batch(raw_rx, events.clone()));

    // Tier 0a: everything cached, at once.
    {
        let cache = lock(&cache);
        let known = cache.known_games()?;
        if !known.is_empty() {
            let _ = events.send(LoadEvent::Games { appids: known });
        }
        let values = cache.all_values()?;
        if !values.is_empty() {
            let _ = events.send(LoadEvent::Fields { values });
        }
        if let Some((Value::Object(tags), _)) = cache.meta("tag_names")? {
            let tags = tags
                .into_iter()
                .filter_map(|(id, name)| Some((id.parse().ok()?, name.as_str()?.to_owned())))
                .collect();
            let _ = events.send(LoadEvent::TagNames { tags });
        }
    }

    let ctx = Arc::new(Ctx {
        cache,
        http,
        config,
        raw: raw_tx,
    });

    // Tier 0b: local Steam files, and tag names, independently of the family list.
    let local = tokio::spawn(load_local(Arc::clone(&ctx)));
    let tags = tokio::spawn(load_tag_names(Arc::clone(&ctx)));

    // Tier 1, then tiers 2 and 3, which need the game list.
    let mut games = load_family(&ctx, family_token.await).await;
    let mut store =
        (!games.is_empty()).then(|| tokio::spawn(load_store(Arc::clone(&ctx), games.clone())));
    // Achievements skip games with local data, and the fallback game list comes from local
    // data, so both wait for the local source.
    let _ = local.await;
    if games.is_empty() {
        // No family list and nothing cached: work on the games Steam knows locally.
        games = local_games(&ctx);
        store = Some(tokio::spawn(load_store(Arc::clone(&ctx), games.clone())));
    }
    let achievements = tokio::spawn(load_achievements(Arc::clone(&ctx), games));

    for task in store.into_iter().chain([tags, achievements]) {
        let _ = task.await;
    }
    drop(ctx); // closes the raw channel, so the batcher flushes and ends
    let _ = batcher.await;
    let _ = events.send(LoadEvent::Finished);
    Ok(())
}

/// Every app the cache marks as a game.
fn local_games<H>(ctx: &Ctx<H>) -> Vec<u32> {
    let mut games: Vec<u32> = lock(&ctx.cache)
        .all_values()
        .unwrap_or_default()
        .into_iter()
        .filter(|v| v.field == Field::AppType && v.value == json!("game"))
        .map(|v| v.appid)
        .collect();
    games.sort_unstable();
    games.dedup();
    games
}

/// Forwards events, merging field changes into one event per [`FLUSH_EVERY`].
async fn batch(mut raw: mpsc::UnboundedReceiver<LoadEvent>, out: mpsc::UnboundedSender<LoadEvent>) {
    let mut pending: Vec<FieldValue> = Vec::new();
    let mut tick = tokio::time::interval(FLUSH_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            event = raw.recv() => match event {
                Some(LoadEvent::Fields { values }) => pending.extend(values),
                Some(other) => { let _ = out.send(other); }
                None => break,
            },
            _ = tick.tick() => {
                if !pending.is_empty() {
                    let _ = out.send(LoadEvent::Fields { values: std::mem::take(&mut pending) });
                }
            }
        }
    }
    if !pending.is_empty() {
        let _ = out.send(LoadEvent::Fields { values: pending });
    }
}

/// appinfo.vdf, the achievement cache and localconfig.vdf.
async fn load_local<H>(ctx: Arc<Ctx<H>>) {
    ctx.status("local", SourceState::Running);
    let config = &ctx.config;
    let mut values = Vec::new();
    let mut errors = Vec::new();

    match read_appinfo(&config.steam_dir.join("appcache/appinfo.vdf")) {
        Ok(info) => {
            for meta in info.records.iter().map(app_meta) {
                if meta.app_type.as_deref() != Some("game") {
                    continue;
                }
                let id = meta.appid;
                let src = Source::AppInfo;
                if let Some(name) = meta.name {
                    values.push(ctx.value(id, Field::Name, json!(name), src));
                }
                values.push(ctx.value(id, Field::AppType, json!("game"), src));
                if let Some(score) = meta.review_score {
                    values.push(ctx.value(id, Field::ReviewScore, json!(score), src));
                    if let Some(label) = review_label(score) {
                        values.push(ctx.value(id, Field::ReviewLabel, json!(label), src));
                    }
                }
                if let Some(p) = meta.review_percentage {
                    values.push(ctx.value(id, Field::ReviewPercentage, json!(p), src));
                }
                if let Some(m) = meta.metacritic_score {
                    values.push(ctx.value(id, Field::MetacriticScore, json!(m), src));
                }
                if !meta.publishers.is_empty() {
                    values.push(ctx.value(id, Field::Publishers, json!(meta.publishers), src));
                }
                if !meta.developers.is_empty() {
                    values.push(ctx.value(id, Field::Developers, json!(meta.developers), src));
                }
                if !meta.tag_ids.is_empty() {
                    values.push(ctx.value(id, Field::TagIds, json!(meta.tag_ids), src));
                }
                if let Some(d) = meta.release_date {
                    values.push(ctx.value(id, Field::ReleaseDate, json!(d), src));
                }
            }
        }
        Err(e) => errors.push(format!("appinfo.vdf: {e}")),
    }

    let user_config = config
        .account
        .userdata_dir(&config.steam_dir)
        .join("config");
    for (appid, progress) in read_all_cached_achievements(&user_config.join("librarycache")) {
        if progress.total > 0 {
            values.push(ctx.value(
                appid,
                Field::Achievements,
                achievements_json(progress),
                Source::LibraryCache,
            ));
        }
    }
    match read_local_playtime(&user_config.join("localconfig.vdf")) {
        Ok(playtime) => {
            for (appid, p) in playtime {
                if let Some(m) = p.minutes {
                    values.push(ctx.value(
                        appid,
                        Field::PlaytimeMinutes,
                        json!(m),
                        Source::LocalConfig,
                    ));
                }
                if let Some(t) = p.last_played {
                    values.push(ctx.value(appid, Field::LastPlayed, json!(t), Source::LocalConfig));
                }
            }
        }
        Err(e) => errors.push(format!("localconfig.vdf: {e}")),
    }

    let state = match ctx.store(values) {
        Err(e) => SourceState::Failed {
            error: e.to_string(),
        },
        Ok(_) if !errors.is_empty() => SourceState::Failed {
            error: errors.join("; "),
        },
        Ok(updated) => SourceState::Done { updated },
    };
    ctx.status("local", state);
}

fn achievements_json(p: AchievementProgress) -> Value {
    json!({ "unlocked": p.unlocked, "total": p.total })
}

/// The family list. Returns the games to work on: the family's playable games, or the cached
/// game set when the family list is unavailable.
async fn load_family<H: Http>(ctx: &Ctx<H>, token: Option<FamilyToken>) -> Vec<u32> {
    ctx.status("family", SourceState::Running);
    let cached = || lock(&ctx.cache).known_games().unwrap_or_default();
    let Some(token) = &token else {
        ctx.status(
            "family",
            SourceState::Skipped {
                reason: "not logged in to Steam".into(),
            },
        );
        return cached();
    };
    if token
        .steamid64
        .is_some_and(|id| id != ctx.config.account.steamid64)
    {
        ctx.status(
            "family",
            SourceState::Skipped {
                reason: "the Steam login is for a different account than this PC's Steam: log in again with the same account".into(),
            },
        );
        return cached();
    }
    if token.is_expired(ctx.config.now) {
        ctx.status(
            "family",
            SourceState::Skipped {
                reason: "Steam session expired: log in again".into(),
            },
        );
        return cached();
    }

    let result = async {
        let Some(group) = retry(|| family::fetch_family_group(&*ctx.http, token)).await? else {
            return Ok(None);
        };
        let steamid = ctx.config.account.steamid64;
        retry(|| family::fetch_shared_apps(&*ctx.http, token, &group, steamid))
            .await
            .map(Some)
    }
    .await;

    match result {
        Ok(Some(apps)) => {
            let games: Vec<_> = apps.iter().filter(|a| a.is_playable_game()).collect();
            let appids: Vec<u32> = games.iter().map(|a| a.appid).collect();
            let mut values = Vec::new();
            for app in &games {
                let (id, src) = (app.appid, Source::Family);
                if !app.name.is_empty() {
                    values.push(ctx.value(id, Field::Name, json!(app.name), src));
                }
                values.push(ctx.value(id, Field::AppType, json!("game"), src));
                // As strings: SteamIDs are too large for JavaScript numbers.
                let owners: Vec<String> = app.owners.iter().map(u64::to_string).collect();
                values.push(ctx.value(id, Field::Owners, json!(owners), src));
                if let Some(t) = app.acquired_at {
                    values.push(ctx.value(id, Field::AcquiredAt, json!(t), src));
                }
                if let Some(t) = app.last_played {
                    values.push(ctx.value(id, Field::LastPlayed, json!(t), src));
                }
                if let Some(m) = app.playtime.filter(|m| *m > 0) {
                    values.push(ctx.value(id, Field::PlaytimeMinutes, json!(m), src));
                }
            }
            if let Err(e) = lock(&ctx.cache).mark_seen(&appids, ctx.config.now) {
                ctx.status(
                    "family",
                    SourceState::Failed {
                        error: e.to_string(),
                    },
                );
                return appids;
            }
            let _ = ctx.raw.send(LoadEvent::Games {
                appids: appids.clone(),
            });
            let state = match ctx.store(values) {
                Ok(updated) => SourceState::Done { updated },
                Err(e) => SourceState::Failed {
                    error: e.to_string(),
                },
            };
            ctx.status("family", state);
            appids
        }
        Ok(None) => {
            ctx.status(
                "family",
                SourceState::Skipped {
                    reason: "this account is not in a Steam Family".into(),
                },
            );
            cached()
        }
        Err(e) => {
            ctx.status(
                "family",
                SourceState::Failed {
                    error: e.to_string(),
                },
            );
            cached()
        }
    }
}

/// Tag names, refreshed weekly.
async fn load_tag_names<H: Http>(ctx: Arc<Ctx<H>>) {
    let fresh = lock(&ctx.cache)
        .meta("tag_names")
        .ok()
        .flatten()
        .is_some_and(|(_, at)| ctx.config.now - at < TAGS_TTL);
    if fresh {
        return;
    }
    ctx.status("tags", SourceState::Running);
    match retry(|| store::fetch_tag_names(&*ctx.http)).await {
        Ok(tags) => {
            let map: HashMap<u32, String> = tags.into_iter().collect();
            let json: serde_json::Map<String, Value> = map
                .iter()
                .map(|(id, name)| (id.to_string(), json!(name)))
                .collect();
            let saved =
                lock(&ctx.cache).put_meta("tag_names", &Value::Object(json), ctx.config.now);
            let updated = map.len();
            let _ = ctx.raw.send(LoadEvent::TagNames { tags: map });
            ctx.status(
                "tags",
                match saved {
                    Ok(()) => SourceState::Done { updated },
                    Err(e) => SourceState::Failed {
                        error: e.to_string(),
                    },
                },
            );
        }
        Err(e) => ctx.status(
            "tags",
            SourceState::Failed {
                error: e.to_string(),
            },
        ),
    }
}

/// Store data for games whose store fields are missing or older than a week.
async fn load_store<H: Http + 'static>(ctx: Arc<Ctx<H>>, games: Vec<u32>) {
    let stale: Vec<u32> = {
        let cache = lock(&ctx.cache);
        games
            .into_iter()
            .filter(|id| {
                cache
                    .fetched_at(*id, Field::ReviewCount)
                    .ok()
                    .flatten()
                    .is_none_or(|at| ctx.config.now - at >= STORE_TTL)
            })
            .collect()
    };
    if stale.is_empty() {
        ctx.status("store", SourceState::Done { updated: 0 });
        return;
    }
    ctx.status("store", SourceState::Running);
    let limit = Arc::new(tokio::sync::Semaphore::new(STORE_PARALLEL));
    let mut tasks = Vec::new();
    for batch in stale.chunks(BATCH_SIZE) {
        let (ctx, limit, batch) = (Arc::clone(&ctx), Arc::clone(&limit), batch.to_vec());
        tasks.push(tokio::spawn(async move {
            let _permit = limit.acquire().await;
            let items =
                retry(|| store::fetch_items(&*ctx.http, &batch, &ctx.config.country)).await?;
            let mut values = Vec::new();
            let mut answered = HashSet::new();
            for item in items {
                let (id, src) = (item.appid, Source::Store);
                answered.insert(id);
                if let Some(name) = item.name {
                    values.push(ctx.value(id, Field::Name, json!(name), src));
                }
                // A missing count is stored as 0, so the game is not asked again for a week.
                values.push(ctx.value(
                    id,
                    Field::ReviewCount,
                    json!(item.review_count.unwrap_or(0)),
                    src,
                ));
                if let Some(s) = item.review_score {
                    values.push(ctx.value(id, Field::ReviewScore, json!(s), src));
                }
                if let Some(p) = item.review_percent {
                    values.push(ctx.value(id, Field::ReviewPercentage, json!(p), src));
                }
                if let Some(l) = item.review_label {
                    values.push(ctx.value(id, Field::ReviewLabel, json!(l), src));
                }
                if !item.publishers.is_empty() {
                    values.push(ctx.value(id, Field::Publishers, json!(item.publishers), src));
                }
                if !item.developers.is_empty() {
                    values.push(ctx.value(id, Field::Developers, json!(item.developers), src));
                }
                values.push(ctx.value(id, Field::PriceCents, json!(item.price_cents), src));
                if !item.tag_ids.is_empty() {
                    values.push(ctx.value(id, Field::TagIds, json!(item.tag_ids), src));
                }
                if let Some(d) = item.release_date {
                    values.push(ctx.value(id, Field::ReleaseDate, json!(d), src));
                }
            }
            // Apps the store doesn't know (delisted) also get a count, to stop re-asking.
            for id in batch.iter().filter(|id| !answered.contains(id)) {
                values.push(ctx.value(*id, Field::ReviewCount, Value::Null, Source::Store));
            }
            ctx.store(values)
                .map_err(|e| SourceError::Format(e.to_string()))
        }));
    }
    finish(&ctx, "store", tasks).await;
}

/// Achievements for games with no local cache entry, through the Web API key.
async fn load_achievements<H: Http + 'static>(ctx: Arc<Ctx<H>>, games: Vec<u32>) {
    let Some(key) = ctx.config.api_key.clone() else {
        ctx.status(
            "achievements",
            SourceState::Skipped {
                reason: "no Web API key".into(),
            },
        );
        return;
    };
    let todo: Vec<u32> = {
        let cache = lock(&ctx.cache);
        let values = cache.all_values().unwrap_or_default();
        let local: HashSet<u32> = values
            .iter()
            .filter(|v| v.field == Field::Achievements && v.source == Source::LibraryCache)
            .map(|v| v.appid)
            .collect();
        games
            .into_iter()
            .filter(|id| !local.contains(id))
            .filter(|id| {
                cache
                    .fetched_at(*id, Field::Achievements)
                    .ok()
                    .flatten()
                    .is_none_or(|at| ctx.config.now - at >= ACHIEVEMENTS_TTL)
            })
            .collect()
    };
    if todo.is_empty() {
        ctx.status("achievements", SourceState::Done { updated: 0 });
        return;
    }
    ctx.status("achievements", SourceState::Running);
    // One cheap check first, so a revoked key gives one clear message, not hundreds of errors.
    if let Ok(false) = achievements::verify_api_key(&*ctx.http, &key).await {
        ctx.status(
            "achievements",
            SourceState::Failed {
                error: KEY_REFUSED.into(),
            },
        );
        return;
    }
    let steamid = ctx.config.account.steamid64;
    // The API answers only for games the user owns, not for family-shared ones.
    let todo = match retry(|| achievements::fetch_owned_appids(&*ctx.http, &key, steamid)).await {
        Ok(owned) => {
            let owned: HashSet<u32> = owned.into_iter().collect();
            todo.into_iter()
                .filter(|id| owned.contains(id))
                .collect::<Vec<_>>()
        }
        Err(e) => {
            ctx.status(
                "achievements",
                SourceState::Failed {
                    error: e.to_string(),
                },
            );
            return;
        }
    };
    // Private game details fail every request the same way: stop after the first one.
    let private = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let limit = Arc::new(tokio::sync::Semaphore::new(ACHIEVEMENTS_PARALLEL));
    let mut tasks = Vec::new();
    for appid in todo {
        let (ctx, limit, key) = (Arc::clone(&ctx), Arc::clone(&limit), key.clone());
        let private = Arc::clone(&private);
        tasks.push(tokio::spawn(async move {
            let _permit = limit.acquire().await;
            if private.load(std::sync::atomic::Ordering::Relaxed) {
                return Err(SourceError::PrivateProfile);
            }
            let progress = retry(|| achievements::fetch_progress(&*ctx.http, &key, steamid, appid))
                .await
                .inspect_err(|e| {
                    if *e == SourceError::PrivateProfile {
                        private.store(true, std::sync::atomic::Ordering::Relaxed);
                    }
                })?;
            // "No achievements" is stored as null, so the game is not asked again today.
            let value = progress.map_or(Value::Null, achievements_json);
            let v = ctx.value(appid, Field::Achievements, value, Source::AchievementsApi);
            ctx.store(vec![v])
                .map_err(|e| SourceError::Format(e.to_string()))
        }));
    }
    finish(&ctx, "achievements", tasks).await;
}

/// Waits for a source's tasks and reports the total, or the first error.
async fn finish<H>(
    ctx: &Ctx<H>,
    source: &str,
    tasks: Vec<tokio::task::JoinHandle<Result<usize, SourceError>>>,
) {
    let mut updated = 0;
    let mut first_error = None;
    let mut failures = 0;
    for task in tasks {
        match task.await {
            Ok(Ok(n)) => updated += n,
            Ok(Err(e)) => {
                failures += 1;
                first_error.get_or_insert(e.to_string());
            }
            Err(e) => {
                failures += 1;
                first_error.get_or_insert(e.to_string());
            }
        }
    }
    let state = match first_error {
        Some(error) if error == SourceError::PrivateProfile.to_string() => {
            SourceState::Failed { error }
        }
        Some(error) => SourceState::Failed {
            error: format!(
                "{failures} request(s) failed, first: {error}; {updated} values updated"
            ),
        },
        None => SourceState::Done { updated },
    };
    ctx.status(source, state);
}

/// Retries transient errors with exponential backoff (1 s, 2 s, 4 s).
async fn retry<T, F, Fut>(mut call: F) -> Result<T, SourceError>
where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = Result<T, SourceError>>,
{
    let mut delay = Duration::from_secs(1);
    let mut attempt = 0;
    loop {
        match call().await {
            Err(e) if e.is_transient() && attempt < RETRIES => {
                attempt += 1;
                tokio::time::sleep(delay).await;
                delay *= 2;
            }
            other => return other,
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::sources::fake::FakeHttp;
    use crate::sources::family::parse_token;

    const NOW: i64 = 1_800_000_000;

    fn steam_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/steam")
    }

    fn token() -> FamilyToken {
        use base64::Engine;
        let b = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        parse_token(&format!(
            "{}.{}.sig",
            b.encode(r#"{"alg":"none"}"#),
            b.encode("{}")
        ))
        .unwrap()
    }

    /// A load setup: the config and the family token the shell would hand over.
    fn config(
        api_key: Option<&str>,
        family_token: Option<FamilyToken>,
    ) -> (LoadConfig, Option<FamilyToken>) {
        (
            LoadConfig {
                steam_dir: steam_dir(),
                account: Account {
                    steamid64: 76_561_197_972_611_406,
                    account_name: "fixture".into(),
                    persona_name: "Fixture".into(),
                    last_login: 0,
                },
                api_key: api_key.map(str::to_owned),
                country: "TR".into(),
                now: NOW,
            },
            family_token,
        )
    }

    fn full_http() -> FakeHttp {
        FakeHttp::default()
            .route(
                "GetFamilyGroupForUser",
                200,
                &FakeHttp::fixture("family-group.json"),
            )
            .route(
                "GetSharedLibraryApps",
                200,
                &FakeHttp::fixture("family-shared-apps.json"),
            )
            .route("GetItems", 200, &FakeHttp::fixture("store-getitems.json"))
            .route("GetTagList", 200, &FakeHttp::fixture("store-taglist.json"))
            .route(
                "GetPlayerAchievements",
                200,
                &FakeHttp::fixture("achievements-620.json"),
            )
            .route("GetOwnedGames", 200, &FakeHttp::fixture("owned-games.json"))
            .route("GetPlayerSummaries", 200, "{}")
    }

    async fn collect(
        cache: SharedCache,
        http: FakeHttp,
        (config, token): (LoadConfig, Option<FamilyToken>),
    ) -> Vec<LoadEvent> {
        let (tx, mut rx) = mpsc::unbounded_channel();
        run(cache, Arc::new(http), config, async { token }, tx)
            .await
            .unwrap();
        let mut events = Vec::new();
        while let Some(e) = rx.recv().await {
            events.push(e);
        }
        events
    }

    fn new_cache() -> SharedCache {
        Arc::new(Mutex::new(Cache::open_in_memory().unwrap()))
    }

    fn fields(events: &[LoadEvent]) -> Vec<&FieldValue> {
        events
            .iter()
            .flat_map(|e| match e {
                LoadEvent::Fields { values } => values.iter().collect(),
                _ => Vec::new(),
            })
            .collect()
    }

    fn state<'a>(events: &'a [LoadEvent], source: &str) -> Option<&'a SourceState> {
        events.iter().rev().find_map(|e| match e {
            LoadEvent::Status { source: s, state } if s == source => Some(state),
            _ => None,
        })
    }

    #[tokio::test]
    async fn a_full_load_fills_every_tier() {
        let cache = new_cache();
        let events = collect(
            Arc::clone(&cache),
            full_http(),
            config(Some("KEY"), Some(token())),
        )
        .await;

        assert!(events.contains(&LoadEvent::Games {
            appids: vec![620, 220]
        }));
        let f = fields(&events);
        let has = |appid, field, source| {
            f.iter()
                .any(|v| v.appid == appid && v.field == field && v.source == source)
        };
        // App 400 is only in appinfo, so its name comes from there. (For 620 the family's name
        // may arrive first and then rightly beats appinfo's.)
        assert!(has(400, Field::Name, Source::AppInfo));
        assert!(has(620, Field::Owners, Source::Family));
        assert!(has(620, Field::ReviewCount, Source::Store));
        assert!(has(620, Field::Achievements, Source::LibraryCache));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, LoadEvent::TagNames { tags } if tags.contains_key(&19)))
        );
        for source in ["local", "family", "store", "tags"] {
            assert!(
                matches!(state(&events, source), Some(SourceState::Done { .. })),
                "{source}"
            );
        }
        // Both games have local achievement data, so the API is not called.
        assert!(matches!(
            state(&events, "achievements"),
            Some(SourceState::Done { updated: 0 })
        ));
        assert_eq!(events.last(), Some(&LoadEvent::Finished));
        assert_eq!(lock(&cache).known_games().unwrap(), vec![220, 620]);
    }

    #[tokio::test]
    async fn a_failing_family_source_does_not_stop_the_others() {
        let cache = new_cache();
        lock(&cache).mark_seen(&[620], NOW - 10).unwrap();
        let http = FakeHttp::default()
            .route("GetFamilyGroupForUser", 401, "")
            .route("GetItems", 200, &FakeHttp::fixture("store-getitems.json"))
            .route("GetTagList", 200, &FakeHttp::fixture("store-taglist.json"));
        let events = collect(cache, http, config(None, Some(token()))).await;
        assert!(matches!(
            state(&events, "family"),
            Some(SourceState::Failed { .. })
        ));
        assert!(matches!(
            state(&events, "local"),
            Some(SourceState::Done { .. })
        ));
        // The store still runs, on the cached game set.
        assert!(
            fields(&events)
                .iter()
                .any(|v| v.appid == 620 && v.source == Source::Store)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_source_does_not_delay_local_data() {
        let http = FakeHttp::default()
            .slow_route(
                "GetItems",
                200,
                &FakeHttp::fixture("store-getitems.json"),
                Duration::from_secs(20),
            )
            .route(
                "GetFamilyGroupForUser",
                200,
                &FakeHttp::fixture("family-group.json"),
            )
            .route(
                "GetSharedLibraryApps",
                200,
                &FakeHttp::fixture("family-shared-apps.json"),
            )
            .route("GetTagList", 200, &FakeHttp::fixture("store-taglist.json"));
        let events = collect(new_cache(), http, config(None, Some(token()))).await;
        let position = |source| {
            events.iter().position(|e| matches!(e, LoadEvent::Fields { values } if values.iter().any(|v| v.source == source)))
        };
        let local = position(Source::AppInfo).unwrap();
        let store = position(Source::Store).unwrap();
        assert!(
            local < store,
            "local data must arrive before the slow store"
        );
    }

    #[tokio::test]
    async fn cached_values_come_first_and_without_a_token_nothing_is_fetched_from_family() {
        let cache = new_cache();
        {
            let mut c = lock(&cache);
            c.mark_seen(&[620], NOW - 100).unwrap();
            c.put(&[FieldValue {
                appid: 620,
                field: Field::ReviewCount,
                value: json!(5),
                source: Source::Store,
                fetched_at: NOW - 100,
            }])
            .unwrap();
        }
        let events = collect(cache, full_http(), config(None, None)).await;
        assert_eq!(events[0], LoadEvent::Games { appids: vec![620] });
        assert!(matches!(&events[1], LoadEvent::Fields { values } if values[0].value == json!(5)));
        assert!(matches!(
            state(&events, "family"),
            Some(SourceState::Skipped { .. })
        ));
        // The cached store value is fresh (100 s old), so the store is not asked.
        assert!(matches!(
            state(&events, "store"),
            Some(SourceState::Done { updated: 0 })
        ));
    }

    #[tokio::test]
    async fn a_refused_key_gives_one_clear_message() {
        let http = FakeHttp::default()
            .route("GetPlayerSummaries", 403, "")
            .route(
                "GetFamilyGroupForUser",
                200,
                &FakeHttp::fixture("family-group.json"),
            )
            .route(
                "GetSharedLibraryApps",
                200,
                &FakeHttp::fixture("family-shared-apps.json"),
            )
            .route("GetItems", 200, &FakeHttp::fixture("store-getitems.json"))
            .route("GetTagList", 200, &FakeHttp::fixture("store-taglist.json"));
        // A Steam folder with no local achievement cache, so the API is needed.
        let mut cfg = config(Some("BAD"), Some(token()));
        cfg.0.steam_dir = std::env::temp_dir().join("steamsift-no-steam");
        let events = collect(new_cache(), http, cfg).await;
        assert_eq!(
            state(&events, "achievements"),
            Some(&SourceState::Failed {
                error: KEY_REFUSED.into()
            })
        );
    }

    #[tokio::test]
    async fn without_a_game_list_the_store_works_on_local_games() {
        let events = collect(new_cache(), full_http(), config(None, None)).await;
        assert!(matches!(
            state(&events, "family"),
            Some(SourceState::Skipped { .. })
        ));
        assert!(
            fields(&events)
                .iter()
                .any(|v| v.appid == 620 && v.source == Source::Store)
        );
    }

    #[tokio::test]
    async fn achievements_are_asked_only_for_owned_games() {
        // No local achievement cache; 620 is owned, 220 is family-shared.
        let mut cfg = config(Some("KEY"), Some(token()));
        cfg.0.steam_dir = std::env::temp_dir().join("steamsift-no-steam");
        let http = full_http();
        let events = collect(new_cache(), http, cfg).await;
        let api: Vec<_> = fields(&events)
            .into_iter()
            .filter(|v| v.source == Source::AchievementsApi)
            .map(|v| v.appid)
            .collect();
        assert_eq!(api, vec![620]);
    }

    #[tokio::test]
    async fn a_login_for_another_account_is_not_used() {
        let mut other = token();
        other.steamid64 = Some(76_561_197_960_287_930);
        let events = collect(new_cache(), full_http(), config(None, Some(other))).await;
        assert!(matches!(
            state(&events, "family"),
            Some(SourceState::Skipped { reason }) if reason.contains("different account")
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn a_slow_session_renewal_does_not_delay_local_data() {
        let (config, token) = config(None, Some(token()));
        let (tx, mut rx) = mpsc::unbounded_channel();
        let slow_token = async move {
            tokio::time::sleep(Duration::from_secs(20)).await;
            token
        };
        run(new_cache(), Arc::new(full_http()), config, slow_token, tx)
            .await
            .unwrap();
        let mut events = Vec::new();
        while let Some(e) = rx.recv().await {
            events.push(e);
        }
        let local = events.iter().position(|e| matches!(e, LoadEvent::Fields { values } if values.iter().any(|v| v.source == Source::AppInfo))).unwrap();
        let family = events.iter().position(|e| matches!(e, LoadEvent::Fields { values } if values.iter().any(|v| v.source == Source::Family))).unwrap();
        assert!(local < family);
    }

    #[tokio::test(start_paused = true)]
    async fn retry_retries_only_transient_errors_and_gives_up() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let calls = AtomicU32::new(0);
        let always_limited = retry(|| async {
            calls.fetch_add(1, Ordering::Relaxed);
            Err::<(), _>(SourceError::RateLimited)
        })
        .await;
        assert_eq!(always_limited, Err(SourceError::RateLimited));
        assert_eq!(calls.swap(0, Ordering::Relaxed), 1 + RETRIES);

        let recovers = retry(|| async {
            let n = calls.fetch_add(1, Ordering::Relaxed);
            if n < 2 {
                Err(SourceError::Status(503))
            } else {
                Ok(n)
            }
        })
        .await;
        assert_eq!(recovers, Ok(2));
        calls.store(0, Ordering::Relaxed);

        let refused = retry(|| async {
            calls.fetch_add(1, Ordering::Relaxed);
            Err::<(), _>(SourceError::Unauthorized(403))
        })
        .await;
        assert_eq!(refused, Err(SourceError::Unauthorized(403)));
        assert_eq!(calls.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn stale_store_data_is_fetched_again() {
        let cache = new_cache();
        {
            let mut c = lock(&cache);
            c.mark_seen(&[620], NOW - 100).unwrap();
            c.put(&[FieldValue {
                appid: 620,
                field: Field::ReviewCount,
                value: json!(5),
                source: Source::Store,
                fetched_at: NOW - STORE_TTL - 1,
            }])
            .unwrap();
        }
        let events = collect(cache, full_http(), config(None, None)).await;
        assert!(
            fields(&events)
                .iter()
                .any(|v| v.appid == 620 && v.field == Field::ReviewCount && v.fetched_at == NOW)
        );
    }

    #[tokio::test(start_paused = true)]
    async fn apps_the_store_does_not_know_are_not_asked_again() {
        let cache = new_cache();
        lock(&cache).mark_seen(&[999], NOW - 100).unwrap();
        let first = collect(Arc::clone(&cache), full_http(), config(None, None)).await;
        assert!(
            fields(&first)
                .iter()
                .any(|v| v.appid == 999 && v.field == Field::ReviewCount && v.value.is_null())
        );
        // A second load with no store route would fail if it asked again.
        let no_store =
            FakeHttp::default().route("GetTagList", 200, &FakeHttp::fixture("store-taglist.json"));
        let second = collect(cache, no_store, config(None, None)).await;
        assert_eq!(
            state(&second, "store"),
            Some(&SourceState::Done { updated: 0 })
        );
    }

    #[tokio::test]
    async fn an_expired_token_is_reported_not_used() {
        let mut expired = token();
        expired.expires_at = Some(NOW - 1);
        let events = collect(new_cache(), full_http(), config(None, Some(expired))).await;
        assert!(matches!(
            state(&events, "family"),
            Some(SourceState::Skipped { reason }) if reason.contains("expired")
        ));
    }

    #[tokio::test(start_paused = true)]
    async fn bursts_of_fields_are_batched() {
        let (raw_tx, raw_rx) = mpsc::unbounded_channel();
        let (out_tx, mut out_rx) = mpsc::unbounded_channel();
        let batcher = tokio::spawn(batch(raw_rx, out_tx));
        for appid in 0..200 {
            raw_tx
                .send(LoadEvent::Fields {
                    values: vec![FieldValue {
                        appid,
                        field: Field::Name,
                        value: json!("x"),
                        source: Source::AppInfo,
                        fetched_at: 0,
                    }],
                })
                .unwrap();
        }
        drop(raw_tx);
        batcher.await.unwrap();
        let mut events = 0;
        let mut values = 0;
        while let Some(LoadEvent::Fields { values: v }) = out_rx.recv().await {
            events += 1;
            values += v.len();
        }
        assert_eq!(values, 200);
        assert!(events <= 2, "{events} events for one burst");
    }
}
