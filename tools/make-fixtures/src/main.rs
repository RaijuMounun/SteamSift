//! Makes sanitized test fixtures from a real Steam account's cloud-storage files.
//!
//! Usage: `cargo run -p make-fixtures -- <Steam>/userdata/<accountid>/config/cloudstorage`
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
        if output.contains(&account_id.to_string()) {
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
    text.replace(
        &(STEAMID64_BASE + account_id).to_string(),
        &(STEAMID64_BASE + FAKE_ACCOUNT_ID).to_string(),
    )
    .replace(&account_id.to_string(), &FAKE_ACCOUNT_ID.to_string())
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
