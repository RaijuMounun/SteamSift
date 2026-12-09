//! Parser for Steam's cloud-storage namespace files
//! (`userdata/<accountid>/config/cloudstorage/cloud-storage-namespace-1.json`).
//!
//! The file is a JSON array of `[key, entry]` pairs. Collection entries have keys starting with
//! `user-collections.`, and their `value` is a JSON object stored as a string. The format is
//! undocumented; see `docs/spikes/2026-12-07-local-steam-data.md`.
//!
//! Unknown fields are kept in [`CloudEntry::extra`], so a later writer can round-trip entries
//! without losing anything Steam added.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// Key prefix of library collections.
pub const COLLECTION_KEY_PREFIX: &str = "user-collections.";

/// One entry of a namespace file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloudEntry {
    pub key: String,
    /// Unix seconds.
    pub timestamp: i64,
    /// Steam's version counter, a decimal string.
    pub version: String,
    /// Absent on deleted entries.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(
        default,
        rename = "is_deleted",
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub is_deleted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict_resolution_method: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub str_method_id: Option<String>,
    /// Fields this parser does not know.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// A library collection, decoded from an entry's `value`.
#[derive(Debug, Clone, PartialEq)]
pub struct Collection {
    /// The id inside the value, e.g. `uc-TDeFdNLI8bAQ`, `favorite` or `hidden`.
    pub id: String,
    /// `None` for a deleted collection.
    pub name: Option<String>,
    pub added: Vec<u32>,
    pub removed: Vec<u32>,
    /// Dynamic collections carry a `filterSpec` and are filled by Steam, not by appid lists.
    pub is_dynamic: bool,
    pub is_deleted: bool,
}

/// The decoded `value` of a collection entry.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CollectionValue {
    id: String,
    name: String,
    #[serde(default)]
    added: Vec<u32>,
    #[serde(default)]
    removed: Vec<u32>,
    #[serde(default)]
    filter_spec: Option<Value>,
}

#[derive(Debug, thiserror::Error)]
pub enum CloudStorageError {
    #[error("could not read {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("namespace file is not valid: {0}")]
    Format(#[from] serde_json::Error),
    #[error("entry {key}: the pair key does not match the entry key {entry_key}")]
    KeyMismatch { key: String, entry_key: String },
    #[error("collection {key}: invalid value: {source}")]
    CollectionValue {
        key: String,
        source: serde_json::Error,
    },
}

/// Parses the text of a namespace file into its entries, in file order.
pub fn parse_namespace(text: &str) -> Result<Vec<CloudEntry>, CloudStorageError> {
    let pairs: Vec<(String, CloudEntry)> = serde_json::from_str(text)?;
    pairs
        .into_iter()
        .map(|(key, entry)| {
            if key == entry.key {
                Ok(entry)
            } else {
                Err(CloudStorageError::KeyMismatch {
                    key,
                    entry_key: entry.key,
                })
            }
        })
        .collect()
}

/// Reads and parses a namespace file.
pub fn read_namespace(path: &Path) -> Result<Vec<CloudEntry>, CloudStorageError> {
    let text = std::fs::read_to_string(path).map_err(|source| CloudStorageError::Io {
        path: path.to_owned(),
        source,
    })?;
    parse_namespace(&text)
}

/// Decodes the library collections among `entries`, deleted ones included.
pub fn collections(entries: &[CloudEntry]) -> Result<Vec<Collection>, CloudStorageError> {
    entries
        .iter()
        .filter_map(|entry| {
            let id = entry.key.strip_prefix(COLLECTION_KEY_PREFIX)?;
            Some(decode_collection(entry, id))
        })
        .collect()
}

fn decode_collection(entry: &CloudEntry, key_id: &str) -> Result<Collection, CloudStorageError> {
    let Some(text) = entry.value.as_deref().filter(|_| !entry.is_deleted) else {
        return Ok(Collection {
            id: key_id.to_owned(),
            name: None,
            added: Vec::new(),
            removed: Vec::new(),
            is_dynamic: false,
            is_deleted: true,
        });
    };
    let value: CollectionValue =
        serde_json::from_str(text).map_err(|source| CloudStorageError::CollectionValue {
            key: entry.key.clone(),
            source,
        })?;
    Ok(Collection {
        id: value.id,
        name: Some(value.name),
        added: value.added,
        removed: value.removed,
        is_dynamic: value.filter_spec.is_some(),
        is_deleted: false,
    })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
      ["user-collections.uc-abc", {"key":"user-collections.uc-abc","timestamp":1,"version":"7",
        "value":"{\"id\":\"uc-abc\",\"name\":\"%100'ledim\",\"added\":[10,20],\"removed\":[]}",
        "conflictResolutionMethod":"custom","strMethodId":"union-collections"}],
      ["user-collections.uc-gone", {"key":"user-collections.uc-gone","timestamp":2,"is_deleted":true,"version":"8"}],
      ["sc-version", {"key":"sc-version","timestamp":3,"value":"6","version":"9","futureField":true}]
    ]"#;

    #[test]
    fn parses_entries_and_keeps_unknown_fields() {
        let entries = parse_namespace(SAMPLE).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(
            entries[2].extra.get("futureField"),
            Some(&Value::Bool(true))
        );
    }

    #[test]
    fn decodes_active_and_deleted_collections() {
        let entries = parse_namespace(SAMPLE).unwrap();
        let cols = collections(&entries).unwrap();
        assert_eq!(cols.len(), 2);
        assert_eq!(cols[0].name.as_deref(), Some("%100'ledim"));
        assert_eq!(cols[0].added, vec![10, 20]);
        assert!(cols[1].is_deleted);
        assert_eq!(cols[1].id, "uc-gone");
    }

    #[test]
    fn rejects_mismatched_keys() {
        let text = r#"[["a", {"key":"b","timestamp":1,"version":"1"}]]"#;
        assert!(matches!(
            parse_namespace(text),
            Err(CloudStorageError::KeyMismatch { .. })
        ));
    }

    #[test]
    fn round_trips_an_entry() {
        let entries = parse_namespace(SAMPLE).unwrap();
        let text = serde_json::to_string(&entries[1]).unwrap();
        let back: CloudEntry = serde_json::from_str(&text).unwrap();
        assert_eq!(back, entries[1]);
        assert!(text.contains("\"is_deleted\":true"));
    }
}
