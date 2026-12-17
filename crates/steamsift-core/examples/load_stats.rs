//! Runs a real load against this computer's Steam and prints a timeline of events, to check
//! the pipeline without the UI: `cargo run -p steamsift-core --example load_stats -- <data dir>`

use steamsift_core::loader::LoadEvent;

#[tokio::main]
async fn main() {
    let data_dir = std::env::args()
        .nth(1)
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("steamsift-load-stats"));
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let started = std::time::Instant::now();
    let load = tokio::spawn(steamsift_core::app::load(data_dir, async { None }, tx));
    while let Some(event) = rx.recv().await {
        let at = started.elapsed().as_millis();
        match event {
            LoadEvent::Games { appids } => println!("{at:>6} ms  games: {}", appids.len()),
            LoadEvent::Fields { values } => {
                let mut sources: Vec<_> = values.iter().map(|v| v.source.as_str()).collect();
                sources.sort_unstable();
                sources.dedup();
                println!(
                    "{at:>6} ms  fields: {} from {}",
                    values.len(),
                    sources.join(", ")
                );
            }
            LoadEvent::TagNames { tags } => println!("{at:>6} ms  tag names: {}", tags.len()),
            LoadEvent::Status { source, state } => println!("{at:>6} ms  {source}: {state:?}"),
            LoadEvent::Finished => println!("{at:>6} ms  finished"),
        }
    }
    if let Ok(Err(e)) = load.await {
        eprintln!("load failed: {e}");
    }
}
