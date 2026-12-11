//! SteamSift's logic, with no UI. The Tauri shell in `src-tauri` only calls into it (spec 001).
//!
//! Every function that touches Steam's files takes the path from its caller, so tests run on
//! fixtures and never on the user's real Steam folder.

pub mod app;
pub mod cache;
pub mod loader;
pub mod secrets;
pub mod sources;
pub mod steam;

/// The app version, from the workspace `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
