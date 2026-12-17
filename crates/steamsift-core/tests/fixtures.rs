//! Parses the sanitized copy of a real account's collection file (spec 001, done condition 2).

#![allow(clippy::unwrap_used)]

use std::path::PathBuf;
use steamsift_core::steam::cloud_storage::{collections, read_namespace};

fn fixture(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/steam")
        .join(name)
}

#[test]
fn reads_the_real_collection_file() {
    let entries = read_namespace(&fixture("cloud-storage-namespace-1.json")).unwrap();
    let cols = collections(&entries).unwrap();

    let named = |name: &str| {
        cols.iter()
            .find(|c| c.name.as_deref() == Some(name))
            .unwrap()
    };

    assert_eq!(cols.len(), 11);
    assert_eq!(cols.iter().filter(|c| c.is_deleted).count(), 5);
    assert!(
        cols.iter()
            .filter(|c| c.is_deleted)
            .all(|c| c.name.is_none())
    );

    // Built-in collections.
    assert!(cols.iter().any(|c| c.id == "favorite"));
    assert!(cols.iter().any(|c| c.id == "hidden"));

    // The user's own collections, with Turkish characters intact.
    assert!(!named("%100'ledim").added.is_empty());
    assert!(!named("%100lenecek").added.is_empty());
    assert!(!named("skimde değil").is_dynamic);

    // One dynamic collection.
    assert_eq!(cols.iter().filter(|c| c.is_dynamic).count(), 1);
}

#[test]
fn keeps_entries_with_and_without_a_conflict_method() {
    let entries = read_namespace(&fixture("cloud-storage-namespace-1.json")).unwrap();
    let collection_entries: Vec<_> = entries
        .iter()
        .filter(|e| e.key.starts_with("user-collections.") && !e.is_deleted)
        .collect();
    assert!(
        collection_entries
            .iter()
            .any(|e| e.conflict_resolution_method.is_some())
    );
    assert!(
        collection_entries
            .iter()
            .any(|e| e.conflict_resolution_method.is_none())
    );
}

#[test]
fn reads_the_real_appinfo_format() {
    use steamsift_core::steam::appinfo::{app_meta, read_appinfo};
    let info = read_appinfo(&fixture("appcache/appinfo.vdf")).unwrap();
    assert_eq!(info.skipped, 0);
    let records = info.records;
    assert!(records.len() >= 4);
    let portal2 = records
        .iter()
        .find(|r| r.appid == 620)
        .map(app_meta)
        .unwrap();
    assert_eq!(portal2.name.as_deref(), Some("Portal 2"));
    assert_eq!(portal2.app_type.as_deref(), Some("game"));
    assert!(portal2.review_score.is_some());
    assert!(portal2.publishers.iter().any(|p| p == "Valve"));
    assert!(!portal2.tag_ids.is_empty());
}

#[test]
fn reads_accounts_playtime_and_cached_achievements() {
    use steamsift_core::steam::local::{
        read_accounts, read_all_cached_achievements, read_local_playtime,
    };
    let accounts = read_accounts(&fixture("config/loginusers.vdf")).unwrap();
    assert_eq!(accounts.len(), 2);
    assert_eq!(accounts[0].persona_name, "Fixture Kullanıcı");
    assert_eq!(accounts[0].account_id(), 12_345_679);

    let userdata = fixture("userdata/12345678/config");
    let playtime = read_local_playtime(&userdata.join("localconfig.vdf")).unwrap();
    assert_eq!(playtime[&620].minutes, Some(754));
    assert_eq!(playtime[&620].last_played, Some(1_780_000_000));
    assert_eq!(playtime[&220].minutes, Some(12));

    let achievements = read_all_cached_achievements(&userdata.join("librarycache"));
    assert_eq!(achievements.len(), 2);
    assert!(achievements[&620].is_complete());
    assert!(!achievements[&220].is_complete());
}
