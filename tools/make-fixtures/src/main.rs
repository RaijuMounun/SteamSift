//! Makes sanitized test fixtures from a real Steam account's cloud-storage files.
//!
//! Usage:
//! - `cargo run -p make-fixtures -- <Steam>/userdata/<accountid>/config/cloudstorage`
//! - `cargo run -p make-fixtures -- --appinfo <Steam>/appcache/appinfo.vdf`: keeps a few
//!   well-known public apps (not the user's library) plus the key string table.
//!
//! Reads the source files only; never writes to them. Output goes to
//! `tests/fixtures/steam/` at the workspace root (spec 001, section 3).

use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::{env, fs, process};

/// Account ID written in place of the real one.
const FAKE_ACCOUNT_ID: u64 = 12_345_678;
/// SteamID64 = this base + account ID.
const STEAMID64_BASE: u64 = 76_561_197_960_265_728;
/// Appids kept per collection list.
const KEEP_APPIDS: usize = 3;
/// Keys whose prefix (before `_` or `.`) is kept only once, e.g. `NewContentRollup_*`.
const ONE_EXAMPLE_PREFIXES: [&str; 2] = ["NewContentRollup", "showcases"];

const FILES: [&str; 3] = [
    "cloud-storage-namespace-1.json",
    "cloud-storage-namespace-1.modified.json",
    "cloud-storage-namespaces.json",
];

fn main() {
    if let Err(e) = run() {
        eprintln!("make-fixtures: {e}");
        process::exit(1);
    }
}

fn run() -> Result<(), String> {
    if env::args().nth(1).as_deref() == Some("--appinfo") {
        let path = env::args()
            .nth(2)
            .ok_or("usage: make-fixtures --appinfo <appinfo.vdf>")?;
        return appinfo_fixture(Path::new(&path));
    }
    let source = env::args()
        .nth(1)
        .map(PathBuf::from)
        .ok_or("usage: make-fixtures <userdata/<accountid>/config/cloudstorage>")?;
    let account_id = account_id_from_path(&source)?;
    let out = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/steam");
    fs::create_dir_all(&out).map_err(|e| format!("create {}: {e}", out.display()))?;

    for name in FILES {
        let text =
            fs::read_to_string(source.join(name)).map_err(|e| format!("read {name}: {e}"))?;
        let mut json: Value =
            serde_json::from_str(&text).map_err(|e| format!("parse {name}: {e}"))?;
        if name == "cloud-storage-namespace-1.json" {
            json = sanitize_namespace(json)?;
        }
        let mut output = serde_json::to_string_pretty(&json).map_err(|e| e.to_string())?;
        output = replace_ids(&output, account_id);
        if contains_number(&output, &account_id.to_string()) {
            return Err(format!("{name}: the account ID is still in the output"));
        }
        fs::write(out.join(name), output + "\n").map_err(|e| format!("write {name}: {e}"))?;
        println!("wrote {name}");
    }
    Ok(())
}

/// Takes the account ID from `.../userdata/<accountid>/config/cloudstorage`.
fn account_id_from_path(path: &Path) -> Result<u64, String> {
    let parts: Vec<_> = path
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    parts
        .iter()
        .position(|p| p.eq_ignore_ascii_case("userdata"))
        .and_then(|i| parts.get(i + 1))
        .and_then(|id| id.parse().ok())
        .ok_or_else(|| "the path must contain userdata/<accountid>".to_owned())
}

fn replace_ids(text: &str, account_id: u64) -> String {
    let text = replace_number(
        text,
        &(STEAMID64_BASE + account_id).to_string(),
        &(STEAMID64_BASE + FAKE_ACCOUNT_ID).to_string(),
    );
    replace_number(&text, &account_id.to_string(), &FAKE_ACCOUNT_ID.to_string())
}

/// Replaces `from` only where it is a whole number, not part of a longer one (an appid or a
/// timestamp that happens to contain the same digits).
fn replace_number(text: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(from) {
        let before = rest[..i].chars().next_back();
        let after = rest[i + from.len()..].chars().next();
        let whole = !before.is_some_and(|c| c.is_ascii_digit())
            && !after.is_some_and(|c| c.is_ascii_digit());
        out.push_str(&rest[..i]);
        out.push_str(if whole { to } else { from });
        rest = &rest[i + from.len()..];
    }
    out.push_str(rest);
    out
}

/// Whether `id` appears as a whole number in `text`.
fn contains_number(text: &str, id: &str) -> bool {
    replace_number(text, id, "") != text
}

/// Trims collection lists and keeps one example of repetitive keys.
fn sanitize_namespace(json: Value) -> Result<Value, String> {
    let Value::Array(entries) = json else {
        return Err("namespace file is not a JSON array".into());
    };
    let mut seen_prefixes = HashSet::new();
    let mut kept = Vec::new();
    for mut entry in entries {
        let key = entry
            .get(0)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        if let Some(prefix) = ONE_EXAMPLE_PREFIXES.iter().find(|p| key.starts_with(*p)) {
            let base = if key.starts_with("showcases-") {
                key.as_str()
            } else {
                prefix
            };
            if !seen_prefixes.insert(base.to_owned()) {
                continue;
            }
        }
        if key.starts_with("user-collections.") {
            trim_collection(&mut entry)?;
        }
        kept.push(entry);
    }
    Ok(Value::Array(kept))
}

/// Shortens `added` and `removed` in a collection's JSON-in-a-string `value`.
fn trim_collection(entry: &mut Value) -> Result<(), String> {
    let Some(value) = entry.get_mut(1).and_then(|e| e.get_mut("value")) else {
        return Ok(()); // deleted collections have no value
    };
    let inner_text = value.as_str().ok_or("collection value is not a string")?;
    let mut inner: Value =
        serde_json::from_str(inner_text).map_err(|e| format!("collection value: {e}"))?;
    for list in ["added", "removed"] {
        if let Some(Value::Array(ids)) = inner.get_mut(list) {
            ids.truncate(KEEP_APPIDS);
        }
    }
    *value = Value::String(serde_json::to_string(&inner).map_err(|e| e.to_string())?);
    Ok(())
}

/// Well-known public apps kept in the appinfo fixture, when the source file has them.
const PUBLIC_APPIDS: [u32; 7] = [220, 620, 730, 440, 570, 400, 271_590];
const APPINFO_V41: u32 = 0x0756_4429;

/// Writes `appinfo.vdf` with only the public apps above. Records are copied byte for byte;
/// their keys point into the string table, which holds key names only, so it is copied whole.
fn appinfo_fixture(source: &Path) -> Result<(), String> {
    let bytes = fs::read(source).map_err(|e| format!("read {}: {e}", source.display()))?;
    let u32_at = |at: usize| -> Result<u32, String> {
        bytes
            .get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .ok_or_else(|| format!("truncated at {at}"))
    };
    if u32_at(0)? != APPINFO_V41 {
        return Err("only appinfo.vdf v41 is supported".into());
    }
    let table_offset = bytes
        .get(8..16)
        .map(|b| i64::from_le_bytes(b.try_into().unwrap_or_default()))
        .and_then(|o| usize::try_from(o).ok())
        .ok_or("bad string table offset")?;

    let mut kept = Vec::new();
    let mut pos = 16;
    loop {
        let appid = u32_at(pos)?;
        if appid == 0 {
            break;
        }
        let size = u32_at(pos + 4)? as usize;
        let end = pos
            .checked_add(8)
            .and_then(|p| p.checked_add(size))
            .ok_or("bad record size")?;
        if PUBLIC_APPIDS.contains(&appid) {
            kept.extend_from_slice(bytes.get(pos..end).ok_or("truncated record")?);
            println!("kept app {appid}");
        }
        pos = end;
    }
    kept.extend(0u32.to_le_bytes());

    let mut out = Vec::new();
    out.extend(APPINFO_V41.to_le_bytes());
    out.extend(bytes.get(4..8).ok_or("truncated header")?);
    out.extend(
        i64::try_from(16 + kept.len())
            .map_err(|e| e.to_string())?
            .to_le_bytes(),
    );
    out.extend(kept);
    out.extend(bytes.get(table_offset..).ok_or("truncated string table")?);

    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/steam");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let dir = dir.join("appcache");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    fs::write(dir.join("appinfo.vdf"), out).map_err(|e| e.to_string())?;
    println!("wrote appinfo.vdf");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replaces_only_whole_numbers() {
        let text = r#"{"owner": 123, "appid": 41230, "time": 1234}"#;
        assert_eq!(
            replace_number(text, "123", "9"),
            r#"{"owner": 9, "appid": 41230, "time": 1234}"#
        );
        assert!(contains_number(text, "123"));
        assert!(!contains_number(r#"{"appid": 41230}"#, "123"));
    }
}
