//! Prints aggregate stats from the real local Steam files, to check the readers:
//! `cargo run -p steamsift-core --example local_stats`

use steamsift_core::steam::local::{
    find_steam_dir, read_accounts, read_all_cached_achievements, read_local_playtime,
};

fn main() {
    let steam = find_steam_dir().expect("Steam not found");
    let accounts = read_accounts(&steam.join("config/loginusers.vdf")).expect("loginusers");
    println!("accounts {}", accounts.len());
    let config = accounts[0].userdata_dir(&steam).join("config");
    let playtime = read_local_playtime(&config.join("localconfig.vdf")).expect("localconfig");
    let played = playtime.values().filter(|p| p.minutes.is_some()).count();
    let achievements = read_all_cached_achievements(&config.join("librarycache"));
    let complete = achievements.values().filter(|a| a.is_complete()).count();
    println!(
        "playtime entries {} with minutes {played}; cached achievements {} complete {complete}",
        playtime.len(),
        achievements.len()
    );
}
