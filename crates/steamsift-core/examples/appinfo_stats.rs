//! Prints aggregate stats for an appinfo.vdf, to check the parser on a real file:
//! `cargo run -p steamsift-core --example appinfo_stats -- <path>`

use steamsift_core::steam::appinfo::{app_meta, read_appinfo};

fn main() {
    let Some(path) = std::env::args().nth(1) else {
        eprintln!("usage: appinfo_stats <appinfo.vdf>");
        std::process::exit(2);
    };
    let started = std::time::Instant::now();
    match read_appinfo(path.as_ref()) {
        Ok(info) => {
            println!("damaged records skipped: {}", info.skipped);
            let metas: Vec<_> = info.records.iter().map(app_meta).collect();
            let games = metas
                .iter()
                .filter(|m| m.app_type.as_deref() == Some("game"))
                .count();
            let reviewed = metas.iter().filter(|m| m.review_score.is_some()).count();
            let named = metas.iter().filter(|m| m.name.is_some()).count();
            println!(
                "apps {} named {named} games {games} with review score {reviewed} in {:?}",
                metas.len(),
                started.elapsed()
            );
        }
        Err(e) => {
            eprintln!("error: {e}");
            std::process::exit(1);
        }
    }
}
