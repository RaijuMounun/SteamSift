//! Parser for Steam's local app metadata cache, `appcache/appinfo.vdf` (binary, v40 and v41).
//!
//! Layout (little-endian), from `docs/research/2026-12-11-m1-data-sources.md`:
//! - header: `u32 magic`, `u32 universe`, and for v41 `i64 string_table_offset`;
//! - records until `appid == 0`: `u32 appid`, `u32 size`, then `size` bytes:
//!   `u32 info_state`, `u32 last_updated`, `u64 pics_token`, `[u8; 20] sha1`,
//!   `u32 change_number`, `[u8; 20] binary_sha1`, then a binary KeyValues blob whose root
//!   holds one `appinfo` object (checked on a real file; the research note missed it);
//! - v41 only: a string table at `string_table_offset`: `u32 count`, then `count`
//!   null-terminated strings. KeyValues keys are `u32` indexes into it. v40 keys are inline.
//!
//! The format is undocumented and Steam changes it; an unknown magic is a clear error.

use std::path::{Path, PathBuf};

const MAGIC_V40: u32 = 0x0756_4428;
const MAGIC_V41: u32 = 0x0756_4429;
/// Bytes in a record before its KeyValues blob.
const RECORD_PREFIX: usize = 4 + 4 + 8 + 20 + 4 + 20;

/// A binary KeyValues value.
#[derive(Debug, Clone, PartialEq)]
pub enum Kv {
    Object(Vec<(String, Kv)>),
    Str(String),
    Int(i32),
    Float(f32),
    Ptr(u32),
    Color(u32),
    U64(u64),
}

impl Kv {
    /// The child with this key, for objects.
    pub fn get(&self, key: &str) -> Option<&Kv> {
        match self {
            Kv::Object(children) => children.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    /// The child with this key, ignoring ASCII case (text VDF files mix `Playtime` and `playTime`).
    pub fn get_ci(&self, key: &str) -> Option<&Kv> {
        self.children()
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(key))
            .map(|(_, v)| v)
    }

    /// Follows a path of keys, ignoring ASCII case.
    pub fn path_ci(&self, keys: &[&str]) -> Option<&Kv> {
        keys.iter().try_fold(self, |node, key| node.get_ci(key))
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Kv::Str(s) => Some(s),
            _ => None,
        }
    }

    /// Integers, also when Steam stored them as strings.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            Kv::Int(i) => Some(i64::from(*i)),
            Kv::Ptr(u) | Kv::Color(u) => Some(i64::from(*u)),
            Kv::U64(u) => i64::try_from(*u).ok(),
            Kv::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }

    /// Children of an object, in file order.
    pub fn children(&self) -> &[(String, Kv)] {
        match self {
            Kv::Object(children) => children,
            _ => &[],
        }
    }
}

/// One app's record.
#[derive(Debug, Clone, PartialEq)]
pub struct AppRecord {
    pub appid: u32,
    /// Unix seconds.
    pub last_updated: u32,
    /// The root object. Real files hold one `appinfo` object with `appid`, `common`, `extended`, ...
    pub data: Kv,
}

/// The fields SteamSift uses from an app's `common` section.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AppMeta {
    pub appid: u32,
    pub name: Option<String>,
    /// Lowercased: `game`, `dlc`, `tool`, ...
    pub app_type: Option<String>,
    pub developers: Vec<String>,
    pub publishers: Vec<String>,
    /// 1 (Overwhelmingly Negative) to 9 (Overwhelmingly Positive); see [`review_label`].
    pub review_score: Option<u8>,
    pub review_percentage: Option<u8>,
    pub metacritic_score: Option<u8>,
    /// Ordered by importance.
    pub tag_ids: Vec<u32>,
    /// Unix seconds.
    pub release_date: Option<i64>,
}

#[derive(Debug, thiserror::Error)]
pub enum AppInfoError {
    #[error("could not read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("unsupported appinfo.vdf format (magic {0:#010x}); Steam may have changed it")]
    UnknownMagic(u32),
    #[error("appinfo.vdf is truncated or corrupt at byte {0}")]
    Truncated(usize),
    #[error("appinfo.vdf: unknown KeyValues type {kind:#04x} at byte {at}")]
    UnknownType { kind: u8, at: usize },
    #[error("appinfo.vdf: string index {0} is outside the string table")]
    BadStringIndex(u32),
    #[error("appinfo.vdf: objects nested deeper than {MAX_DEPTH} levels at byte {0}")]
    TooDeep(usize),
}

/// Real records nest about 6 levels; the limit only stops a damaged file from overflowing the
/// stack.
pub const MAX_DEPTH: usize = 64;

/// The parsed file.
#[derive(Debug, Clone, PartialEq)]
pub struct AppInfo {
    pub records: Vec<AppRecord>,
    /// Records whose data could not be read. They are left out, so one damaged record (or a
    /// type Steam adds later) does not lose the whole file.
    pub skipped: usize,
}

/// Reads and parses an `appinfo.vdf` file.
pub fn read_appinfo(path: &Path) -> Result<AppInfo, AppInfoError> {
    let bytes = std::fs::read(path).map_err(|source| AppInfoError::Io {
        path: path.to_owned(),
        source,
    })?;
    parse_appinfo(&bytes)
}

/// Parses the bytes of an `appinfo.vdf` file. A bad header, string table or record size fails
/// the whole file; bad data inside one record only skips that record.
pub fn parse_appinfo(bytes: &[u8]) -> Result<AppInfo, AppInfoError> {
    let mut r = Reader { bytes, pos: 0 };
    let magic = r.u32()?;
    let _universe = r.u32()?;
    let strings = match magic {
        MAGIC_V41 => {
            let offset = r.i64()?;
            let offset = usize::try_from(offset).map_err(|_| AppInfoError::Truncated(8))?;
            Some(read_string_table(bytes, offset)?)
        }
        MAGIC_V40 => None,
        other => return Err(AppInfoError::UnknownMagic(other)),
    };
    let keys = Keys {
        table: strings.as_deref(),
    };

    let mut records = Vec::new();
    let mut skipped = 0;
    loop {
        let appid = r.u32()?;
        if appid == 0 {
            break;
        }
        let size = r.u32()? as usize;
        let start = r.pos;
        let end = start
            .checked_add(size)
            .ok_or(AppInfoError::Truncated(start))?;
        if end > bytes.len() || size < RECORD_PREFIX {
            return Err(AppInfoError::Truncated(start));
        }
        let _info_state = r.u32()?;
        let last_updated = r.u32()?;
        r.pos = start + RECORD_PREFIX;
        let mut body = Reader {
            bytes: &bytes[..end],
            pos: r.pos,
        };
        match read_object(&mut body, &keys, 0) {
            Ok(children) => records.push(AppRecord {
                appid,
                last_updated,
                data: Kv::Object(children),
            }),
            Err(_) => skipped += 1,
        }
        r.pos = end;
    }
    Ok(AppInfo { records, skipped })
}

/// Extracts the fields SteamSift uses from a record.
pub fn app_meta(record: &AppRecord) -> AppMeta {
    // Real files wrap everything in an `appinfo` object; accept both shapes.
    let root = record.data.get("appinfo").unwrap_or(&record.data);
    let common = root.get("common");
    let field = |key: &str| common.and_then(|c| c.get(key));
    let small = |key: &str| {
        field(key)
            .and_then(Kv::as_i64)
            .and_then(|v| u8::try_from(v).ok())
            .filter(|v| *v > 0)
    };

    let mut developers = Vec::new();
    let mut publishers = Vec::new();
    for (_, assoc) in field("associations").map(Kv::children).unwrap_or_default() {
        let name = assoc.get("name").and_then(Kv::as_str).map(str::to_owned);
        match (assoc.get("type").and_then(Kv::as_str), name) {
            (Some("developer"), Some(n)) => developers.push(n),
            (Some("publisher"), Some(n)) => publishers.push(n),
            _ => {}
        }
    }

    AppMeta {
        appid: record.appid,
        name: field("name").and_then(Kv::as_str).map(str::to_owned),
        app_type: field("type")
            .and_then(Kv::as_str)
            .map(str::to_ascii_lowercase),
        developers,
        publishers,
        review_score: small("review_score"),
        review_percentage: field("review_percentage")
            .and_then(Kv::as_i64)
            .and_then(|v| u8::try_from(v).ok()),
        metacritic_score: small("metacritic_score"),
        tag_ids: field("store_tags")
            .map(Kv::children)
            .unwrap_or_default()
            .iter()
            .filter_map(|(_, v)| v.as_i64().and_then(|id| u32::try_from(id).ok()))
            .collect(),
        release_date: field("steam_release_date")
            .and_then(Kv::as_i64)
            .filter(|v| *v > 0),
    }
}

/// Steam's English label for a review score bucket.
pub fn review_label(score: u8) -> Option<&'static str> {
    Some(match score {
        1 => "Overwhelmingly Negative",
        2 => "Very Negative",
        3 => "Negative",
        4 => "Mostly Negative",
        5 => "Mixed",
        6 => "Mostly Positive",
        7 => "Positive",
        8 => "Very Positive",
        9 => "Overwhelmingly Positive",
        _ => return None,
    })
}

struct Keys<'a> {
    table: Option<&'a [String]>,
}

fn read_string_table(bytes: &[u8], offset: usize) -> Result<Vec<String>, AppInfoError> {
    let mut r = Reader { bytes, pos: offset };
    let count = r.u32()? as usize;
    // Each string needs at least its terminator, so a count larger than the rest is corrupt.
    if count > bytes.len().saturating_sub(r.pos) {
        return Err(AppInfoError::Truncated(offset));
    }
    (0..count).map(|_| r.cstring()).collect()
}

fn read_object(
    r: &mut Reader<'_>,
    keys: &Keys<'_>,
    depth: usize,
) -> Result<Vec<(String, Kv)>, AppInfoError> {
    if depth > MAX_DEPTH {
        return Err(AppInfoError::TooDeep(r.pos));
    }
    let mut children = Vec::new();
    loop {
        let at = r.pos;
        let kind = r.u8()?;
        if kind == 0x08 {
            return Ok(children);
        }
        let key = match keys.table {
            Some(table) => {
                let index = r.u32()?;
                table
                    .get(index as usize)
                    .cloned()
                    .ok_or(AppInfoError::BadStringIndex(index))?
            }
            None => r.cstring()?,
        };
        let value = match kind {
            0x00 => Kv::Object(read_object(r, keys, depth + 1)?),
            0x01 => Kv::Str(r.cstring()?),
            0x02 => Kv::Int(r.i32()?),
            0x03 => Kv::Float(f32::from_bits(r.u32()?)),
            0x04 => Kv::Ptr(r.u32()?),
            0x05 => Kv::Str(r.wstring()?),
            0x06 => Kv::Color(r.u32()?),
            0x07 => Kv::U64(r.u64()?),
            other => return Err(AppInfoError::UnknownType { kind: other, at }),
        };
        children.push((key, value));
    }
}

/// A bounds-checked little-endian reader.
struct Reader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Result<[u8; N], AppInfoError> {
        let end = self
            .pos
            .checked_add(N)
            .ok_or(AppInfoError::Truncated(self.pos))?;
        let slice = self
            .bytes
            .get(self.pos..end)
            .ok_or(AppInfoError::Truncated(self.pos))?;
        self.pos = end;
        let mut out = [0; N];
        out.copy_from_slice(slice);
        Ok(out)
    }

    fn u8(&mut self) -> Result<u8, AppInfoError> {
        Ok(self.take::<1>()?[0])
    }
    fn u32(&mut self) -> Result<u32, AppInfoError> {
        self.take().map(u32::from_le_bytes)
    }
    fn i32(&mut self) -> Result<i32, AppInfoError> {
        self.take().map(i32::from_le_bytes)
    }
    fn u64(&mut self) -> Result<u64, AppInfoError> {
        self.take().map(u64::from_le_bytes)
    }
    fn i64(&mut self) -> Result<i64, AppInfoError> {
        self.take().map(i64::from_le_bytes)
    }

    fn cstring(&mut self) -> Result<String, AppInfoError> {
        let rest = self
            .bytes
            .get(self.pos..)
            .ok_or(AppInfoError::Truncated(self.pos))?;
        let len = rest
            .iter()
            .position(|b| *b == 0)
            .ok_or(AppInfoError::Truncated(self.pos))?;
        let s = String::from_utf8_lossy(&rest[..len]).into_owned();
        self.pos += len + 1;
        Ok(s)
    }

    fn wstring(&mut self) -> Result<String, AppInfoError> {
        let mut units = Vec::new();
        loop {
            let unit = u16::from_le_bytes(self.take()?);
            if unit == 0 {
                return Ok(String::from_utf16_lossy(&units));
            }
            units.push(unit);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Builds a v41 file with the given records (appid, KeyValues bytes) and string table.
    fn build_v41(records: &[(u32, Vec<u8>)], strings: &[&str]) -> Vec<u8> {
        let mut body = Vec::new();
        for (appid, kv) in records {
            body.extend(appid.to_le_bytes());
            let size = (RECORD_PREFIX + kv.len()) as u32;
            body.extend(size.to_le_bytes());
            body.extend(2u32.to_le_bytes()); // info_state
            body.extend(1_700_000_000u32.to_le_bytes()); // last_updated
            body.extend([0u8; RECORD_PREFIX - 8]);
            body.extend(kv);
        }
        body.extend(0u32.to_le_bytes());
        let table_offset = (16 + body.len()) as i64;
        let mut out = Vec::new();
        out.extend(MAGIC_V41.to_le_bytes());
        out.extend(1u32.to_le_bytes());
        out.extend(table_offset.to_le_bytes());
        out.extend(body);
        out.extend((strings.len() as u32).to_le_bytes());
        for s in strings {
            out.extend(s.as_bytes());
            out.push(0);
        }
        out
    }

    /// KeyValues writer for tests: keys are string-table indexes.
    struct Kvw(Vec<u8>);
    impl Kvw {
        fn obj(mut self, key: u32) -> Self {
            self.0.push(0x00);
            self.0.extend(key.to_le_bytes());
            self
        }
        fn str(mut self, key: u32, v: &str) -> Self {
            self.0.push(0x01);
            self.0.extend(key.to_le_bytes());
            self.0.extend(v.as_bytes());
            self.0.push(0);
            self
        }
        fn int(mut self, key: u32, v: i32) -> Self {
            self.0.push(0x02);
            self.0.extend(key.to_le_bytes());
            self.0.extend(v.to_le_bytes());
            self
        }
        fn end(mut self) -> Self {
            self.0.push(0x08);
            self
        }
    }

    const STRINGS: [&str; 12] = [
        "common",
        "name",
        "type",
        "review_score",
        "review_percentage",
        "associations",
        "0",
        "1",
        "store_tags",
        "metacritic_score",
        "steam_release_date",
        "appid",
    ];

    fn sample_app() -> Vec<u8> {
        Kvw(Vec::new())
            .int(11, 620)
            .obj(0)
            .str(1, "Portal 2")
            .str(2, "Game")
            .int(3, 9)
            .int(4, 98)
            .int(9, 95)
            .int(10, 1_303_171_200)
            .obj(5)
            .obj(6)
            .str(2, "developer")
            .str(1, "Valve")
            .end()
            .obj(7)
            .str(2, "publisher")
            .str(1, "Valve")
            .end()
            .end()
            .obj(8)
            .int(6, 1663)
            .int(7, 3843)
            .end()
            .end()
            .end()
            .0
    }

    #[test]
    fn parses_a_v41_record() {
        let bytes = build_v41(&[(620, sample_app())], &STRINGS);
        let records = parse_appinfo(&bytes).unwrap().records;
        assert_eq!(records.len(), 1);
        let meta = app_meta(&records[0]);
        assert_eq!(meta.appid, 620);
        assert_eq!(meta.name.as_deref(), Some("Portal 2"));
        assert_eq!(meta.app_type.as_deref(), Some("game"));
        assert_eq!(meta.review_score, Some(9));
        assert_eq!(meta.review_percentage, Some(98));
        assert_eq!(meta.metacritic_score, Some(95));
        assert_eq!(meta.developers, vec!["Valve"]);
        assert_eq!(meta.publishers, vec!["Valve"]);
        assert_eq!(meta.tag_ids, vec![1663, 3843]);
        assert_eq!(meta.release_date, Some(1_303_171_200));
        assert_eq!(review_label(9), Some("Overwhelmingly Positive"));
    }

    #[test]
    fn missing_fields_are_none() {
        let kv = Kvw(Vec::new()).obj(0).str(1, "Bare").end().end().0;
        let bytes = build_v41(&[(1, kv)], &STRINGS);
        let meta = app_meta(&parse_appinfo(&bytes).unwrap().records[0]);
        assert_eq!(meta.review_score, None);
        assert!(meta.publishers.is_empty());
    }

    #[test]
    fn rejects_an_unknown_version() {
        let mut bytes = build_v41(&[], &STRINGS);
        bytes[0] = 0x2a; // v42
        assert!(matches!(
            parse_appinfo(&bytes),
            Err(AppInfoError::UnknownMagic(0x0756_442a))
        ));
    }

    #[test]
    fn rejects_truncated_input_without_panicking() {
        let bytes = build_v41(&[(620, sample_app())], &STRINGS);
        for cut in [3, 15, 20, 40, 100] {
            assert!(parse_appinfo(&bytes[..cut]).is_err(), "cut at {cut}");
        }
    }

    #[test]
    fn skips_only_the_damaged_record() {
        let bad_index = Kvw(Vec::new()).str(999, "x").end().0;
        let mut unknown_type = Kvw(Vec::new()).0;
        unknown_type.extend([0x0f, 0, 0, 0, 0]);
        let bytes = build_v41(
            &[(1, bad_index), (2, unknown_type), (620, sample_app())],
            &STRINGS,
        );
        let info = parse_appinfo(&bytes).unwrap();
        assert_eq!(info.skipped, 2);
        assert_eq!(info.records.len(), 1);
        assert_eq!(info.records[0].appid, 620);
    }

    #[test]
    fn deep_nesting_is_an_error_not_a_crash() {
        let mut kv = Kvw(Vec::new());
        for _ in 0..10_000 {
            kv = kv.obj(0);
        }
        let bytes = build_v41(&[(1, kv.0)], &STRINGS);
        assert_eq!(parse_appinfo(&bytes).unwrap().skipped, 1);
    }

    #[test]
    fn parses_a_v40_record_with_inline_keys() {
        let mut kv = Vec::new();
        kv.push(0x00);
        kv.extend(b"common\0");
        kv.push(0x01);
        kv.extend(b"name\0Half-Life\0");
        kv.push(0x07);
        kv.extend(b"big\0");
        kv.extend(7u64.to_le_bytes());
        kv.extend([0x08, 0x08]);
        let mut bytes = Vec::new();
        bytes.extend(MAGIC_V40.to_le_bytes());
        bytes.extend(1u32.to_le_bytes());
        bytes.extend(70u32.to_le_bytes());
        bytes.extend(((RECORD_PREFIX + kv.len()) as u32).to_le_bytes());
        bytes.extend([0u8; RECORD_PREFIX]);
        bytes.extend(kv);
        bytes.extend(0u32.to_le_bytes());
        let info = parse_appinfo(&bytes).unwrap();
        let meta = app_meta(&info.records[0]);
        assert_eq!(meta.appid, 70);
        assert_eq!(meta.name.as_deref(), Some("Half-Life"));
    }
}
