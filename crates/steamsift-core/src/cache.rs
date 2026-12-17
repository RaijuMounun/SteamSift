//! SteamSift's local cache: one SQLite row per game and field (spec 002, section 3).
//!
//! Each field is stored on its own, so every source can update its fields independently and the
//! UI can show each one as soon as it arrives. New fields need no schema change.

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

/// Schema version, kept in SQLite's `user_version`.
const SCHEMA_VERSION: i32 = 1;

/// A field of a game.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Name,
    AppType,
    Owners,
    AcquiredAt,
    PlaytimeMinutes,
    LastPlayed,
    ReviewScore,
    ReviewPercentage,
    ReviewCount,
    ReviewLabel,
    Developers,
    Publishers,
    PriceCents,
    TagIds,
    MetacriticScore,
    ReleaseDate,
    Achievements,
}

impl Field {
    pub const ALL: [Field; 17] = [
        Field::Name,
        Field::AppType,
        Field::Owners,
        Field::AcquiredAt,
        Field::PlaytimeMinutes,
        Field::LastPlayed,
        Field::ReviewScore,
        Field::ReviewPercentage,
        Field::ReviewCount,
        Field::ReviewLabel,
        Field::Developers,
        Field::Publishers,
        Field::PriceCents,
        Field::TagIds,
        Field::MetacriticScore,
        Field::ReleaseDate,
        Field::Achievements,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Field::Name => "name",
            Field::AppType => "app_type",
            Field::Owners => "owners",
            Field::AcquiredAt => "acquired_at",
            Field::PlaytimeMinutes => "playtime_minutes",
            Field::LastPlayed => "last_played",
            Field::ReviewScore => "review_score",
            Field::ReviewPercentage => "review_percentage",
            Field::ReviewCount => "review_count",
            Field::ReviewLabel => "review_label",
            Field::Developers => "developers",
            Field::Publishers => "publishers",
            Field::PriceCents => "price_cents",
            Field::TagIds => "tag_ids",
            Field::MetacriticScore => "metacritic_score",
            Field::ReleaseDate => "release_date",
            Field::Achievements => "achievements",
        }
    }

    pub fn parse(s: &str) -> Option<Field> {
        Field::ALL.into_iter().find(|f| f.as_str() == s)
    }
}

/// Where a value came from. A value only replaces one of the same or a lower rank
/// (spec 002: network beats local Steam files).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    AppInfo,
    LocalConfig,
    LibraryCache,
    Family,
    Store,
    AchievementsApi,
}

impl Source {
    pub fn as_str(self) -> &'static str {
        match self {
            Source::AppInfo => "appinfo",
            Source::LocalConfig => "localconfig",
            Source::LibraryCache => "librarycache",
            Source::Family => "family",
            Source::Store => "store",
            Source::AchievementsApi => "achievements_api",
        }
    }

    pub fn parse(s: &str) -> Option<Source> {
        [
            Source::AppInfo,
            Source::LocalConfig,
            Source::LibraryCache,
            Source::Family,
            Source::Store,
            Source::AchievementsApi,
        ]
        .into_iter()
        .find(|x| x.as_str() == s)
    }

    fn rank(self) -> u8 {
        match self {
            Source::AppInfo | Source::LocalConfig | Source::LibraryCache => 0,
            Source::Family | Source::Store | Source::AchievementsApi => 1,
        }
    }
}

/// One cached field value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FieldValue {
    pub appid: u32,
    pub field: Field,
    pub value: Value,
    pub source: Source,
    /// Unix seconds.
    pub fetched_at: i64,
}

#[derive(Debug, thiserror::Error)]
pub enum CacheError {
    #[error("cache database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("cache value is not valid JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("cache was written by a newer SteamSift (schema {0})")]
    NewerSchema(i32),
    #[error("cache file error: {0}")]
    Io(std::io::Error),
}

#[derive(Debug)]
pub struct Cache {
    conn: Connection,
}

impl Cache {
    /// Opens or creates the cache file.
    pub fn open(path: &Path) -> Result<Cache, CacheError> {
        Cache::init(Connection::open(path)?)
    }

    /// An in-memory cache, for tests.
    pub fn open_in_memory() -> Result<Cache, CacheError> {
        Cache::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Cache, CacheError> {
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let version: i32 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(CacheError::NewerSchema(version));
        }
        if version < 1 {
            conn.execute_batch(
                "CREATE TABLE game (
                     appid      INTEGER PRIMARY KEY,
                     first_seen INTEGER NOT NULL,
                     last_seen  INTEGER NOT NULL
                 );
                 CREATE TABLE game_field (
                     appid      INTEGER NOT NULL,
                     field      TEXT    NOT NULL,
                     value_json TEXT    NOT NULL,
                     source     TEXT    NOT NULL,
                     fetched_at INTEGER NOT NULL,
                     PRIMARY KEY (appid, field)
                 ) WITHOUT ROWID;
                 CREATE TABLE meta (
                     key        TEXT PRIMARY KEY,
                     value_json TEXT    NOT NULL,
                     fetched_at INTEGER NOT NULL
                 );
                 PRAGMA user_version = 1;",
            )?;
        }
        Ok(Cache { conn })
    }

    /// Stores values in one transaction. A value is skipped when the stored one comes from a
    /// higher-ranked source. Returns the values actually stored, for the UI.
    pub fn put(&mut self, values: &[FieldValue]) -> Result<Vec<FieldValue>, CacheError> {
        let tx = self.conn.transaction()?;
        let mut stored = Vec::new();
        {
            let mut existing = tx.prepare_cached(
                "SELECT source, value_json, fetched_at FROM game_field WHERE appid = ?1 AND field = ?2",
            )?;
            let mut upsert = tx.prepare_cached(
                "INSERT INTO game_field (appid, field, value_json, source, fetched_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (appid, field) DO UPDATE SET
                     value_json = excluded.value_json,
                     source     = excluded.source,
                     fetched_at = excluded.fetched_at",
            )?;
            for v in values {
                let json = serde_json::to_string(&v.value)?;
                let old: Option<(String, String, i64)> = existing
                    .query_row(params![v.appid, v.field.as_str()], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                    })
                    .optional()?;
                if let Some((old_source, old_json, old_at)) = old {
                    let old_rank = Source::parse(&old_source).map_or(0, Source::rank);
                    // Achievements change as the user plays, so the newest reading wins,
                    // whichever source it came from.
                    let keep_old = if v.field == Field::Achievements {
                        old_at > v.fetched_at
                    } else {
                        old_rank > v.source.rank()
                    };
                    if keep_old {
                        continue;
                    }
                    if old_json == json && old_source == v.source.as_str() {
                        // Same value: only refresh the timestamp, and don't notify the UI.
                        upsert.execute(params![
                            v.appid,
                            v.field.as_str(),
                            json,
                            v.source.as_str(),
                            v.fetched_at
                        ])?;
                        continue;
                    }
                }
                upsert.execute(params![
                    v.appid,
                    v.field.as_str(),
                    json,
                    v.source.as_str(),
                    v.fetched_at
                ])?;
                stored.push(v.clone());
            }
        }
        tx.commit()?;
        Ok(stored)
    }

    /// Every cached value.
    pub fn all_values(&self) -> Result<Vec<FieldValue>, CacheError> {
        let mut stmt = self
            .conn
            .prepare("SELECT appid, field, value_json, source, fetched_at FROM game_field")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, u32>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (appid, field, json, source, fetched_at) = row?;
            // Rows from an unknown (newer) field or source, or a damaged value, are skipped,
            // not fatal: the next load fetches them again.
            let (Some(field), Some(source), Ok(value)) = (
                Field::parse(&field),
                Source::parse(&source),
                serde_json::from_str(&json),
            ) else {
                continue;
            };
            out.push(FieldValue {
                appid,
                field,
                value,
                source,
                fetched_at,
            });
        }
        Ok(out)
    }

    /// When a field was last fetched, if it is cached.
    pub fn fetched_at(&self, appid: u32, field: Field) -> Result<Option<i64>, CacheError> {
        Ok(self
            .conn
            .query_row(
                "SELECT fetched_at FROM game_field WHERE appid = ?1 AND field = ?2",
                params![appid, field.as_str()],
                |r| r.get(0),
            )
            .optional()?)
    }

    /// Records that these games exist now. Returns the ones never seen before (for M5's New).
    pub fn mark_seen(&mut self, appids: &[u32], now: i64) -> Result<Vec<u32>, CacheError> {
        let tx = self.conn.transaction()?;
        let mut new = Vec::new();
        {
            let mut insert = tx.prepare_cached(
                "INSERT INTO game (appid, first_seen, last_seen) VALUES (?1, ?2, ?2)
                 ON CONFLICT (appid) DO UPDATE SET last_seen = excluded.last_seen
                 RETURNING first_seen",
            )?;
            for appid in appids {
                let first_seen: i64 = insert.query_row(params![appid, now], |r| r.get(0))?;
                if first_seen == now {
                    new.push(*appid);
                }
            }
        }
        tx.commit()?;
        Ok(new)
    }

    /// Stores a value that belongs to no game, such as the tag name list.
    pub fn put_meta(&self, key: &str, value: &Value, now: i64) -> Result<(), CacheError> {
        self.conn.execute(
            "INSERT INTO meta (key, value_json, fetched_at) VALUES (?1, ?2, ?3)
             ON CONFLICT (key) DO UPDATE SET value_json = excluded.value_json,
                                             fetched_at = excluded.fetched_at",
            params![key, serde_json::to_string(value)?, now],
        )?;
        Ok(())
    }

    /// A stored non-game value and when it was fetched.
    pub fn meta(&self, key: &str) -> Result<Option<(Value, i64)>, CacheError> {
        let row: Option<(String, i64)> = self
            .conn
            .query_row(
                "SELECT value_json, fetched_at FROM meta WHERE key = ?1",
                params![key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        row.map(|(json, at)| Ok((serde_json::from_str(&json)?, at)))
            .transpose()
    }

    /// The games in the last family list seen. Games that left the family since are left out.
    pub fn known_games(&self) -> Result<Vec<u32>, CacheError> {
        let mut stmt = self.conn.prepare(
            "SELECT appid FROM game WHERE last_seen = (SELECT MAX(last_seen) FROM game)
             ORDER BY appid",
        )?;
        let rows = stmt.query_map([], |r| r.get(0))?;
        Ok(rows.collect::<Result<_, _>>()?)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn value(appid: u32, field: Field, value: Value, source: Source, at: i64) -> FieldValue {
        FieldValue {
            appid,
            field,
            value,
            source,
            fetched_at: at,
        }
    }

    #[test]
    fn values_round_trip() {
        let mut cache = Cache::open_in_memory().unwrap();
        let v = value(620, Field::Publishers, json!(["Valve"]), Source::Store, 10);
        assert_eq!(
            cache.put(std::slice::from_ref(&v)).unwrap(),
            vec![v.clone()]
        );
        assert_eq!(cache.all_values().unwrap(), vec![v]);
        assert_eq!(cache.fetched_at(620, Field::Publishers).unwrap(), Some(10));
        assert_eq!(cache.fetched_at(620, Field::Name).unwrap(), None);
    }

    #[test]
    fn network_values_beat_local_ones() {
        let mut cache = Cache::open_in_memory().unwrap();
        cache
            .put(&[value(1, Field::Name, json!("Store name"), Source::Store, 5)])
            .unwrap();
        let stored = cache
            .put(&[value(
                1,
                Field::Name,
                json!("Local name"),
                Source::AppInfo,
                6,
            )])
            .unwrap();
        assert!(stored.is_empty());
        assert_eq!(cache.all_values().unwrap()[0].value, json!("Store name"));
        // A newer network value still replaces it.
        let stored = cache
            .put(&[value(1, Field::Name, json!("New"), Source::Family, 7)])
            .unwrap();
        assert_eq!(stored.len(), 1);
    }

    #[test]
    fn unchanged_values_are_not_reported_again() {
        let mut cache = Cache::open_in_memory().unwrap();
        let v = value(1, Field::ReviewCount, json!(100), Source::Store, 1);
        cache.put(std::slice::from_ref(&v)).unwrap();
        let again = FieldValue { fetched_at: 2, ..v };
        assert!(cache.put(&[again]).unwrap().is_empty());
        assert_eq!(cache.fetched_at(1, Field::ReviewCount).unwrap(), Some(2));
    }

    #[test]
    fn mark_seen_reports_only_new_games() {
        let mut cache = Cache::open_in_memory().unwrap();
        assert_eq!(cache.mark_seen(&[1, 2], 100).unwrap(), vec![1, 2]);
        assert_eq!(cache.mark_seen(&[1, 2, 3], 200).unwrap(), vec![3]);
        assert_eq!(cache.known_games().unwrap(), vec![1, 2, 3]);
    }

    #[test]
    fn reopening_a_file_keeps_data() {
        let dir = std::env::temp_dir().join(format!("steamsift-cache-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("cache.db");
        {
            let mut cache = Cache::open(&path).unwrap();
            cache
                .put(&[value(1, Field::Name, json!("A"), Source::AppInfo, 1)])
                .unwrap();
        }
        let cache = Cache::open(&path).unwrap();
        assert_eq!(cache.all_values().unwrap().len(), 1);
        drop(cache);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn newer_achievements_win_whatever_the_source() {
        let mut cache = Cache::open_in_memory().unwrap();
        let api = value(
            1,
            Field::Achievements,
            Value::Null,
            Source::AchievementsApi,
            10,
        );
        cache.put(&[api]).unwrap();
        let local = value(
            1,
            Field::Achievements,
            json!({"unlocked": 1, "total": 2}),
            Source::LibraryCache,
            20,
        );
        assert_eq!(
            cache.put(std::slice::from_ref(&local)).unwrap(),
            vec![local.clone()]
        );
        let older = value(
            1,
            Field::Achievements,
            Value::Null,
            Source::AchievementsApi,
            15,
        );
        assert!(cache.put(&[older]).unwrap().is_empty());
    }

    #[test]
    fn a_damaged_row_is_skipped() {
        let mut cache = Cache::open_in_memory().unwrap();
        cache
            .put(&[value(1, Field::Name, json!("ok"), Source::AppInfo, 1)])
            .unwrap();
        cache
            .conn
            .execute(
                "INSERT INTO game_field VALUES (2, 'name', 'not json', 'appinfo', 1)",
                [],
            )
            .unwrap();
        assert_eq!(cache.all_values().unwrap().len(), 1);
    }

    #[test]
    fn games_that_left_the_family_are_not_known() {
        let mut cache = Cache::open_in_memory().unwrap();
        cache.mark_seen(&[1, 2], 100).unwrap();
        cache.mark_seen(&[1], 200).unwrap();
        assert_eq!(cache.known_games().unwrap(), vec![1]);
    }
}
