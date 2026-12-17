//! Thin Tauri shell: typed commands and the window. No logic here (spec 001); everything is in
//! `steamsift_core::app`.

use steamsift_core::app::{self, SetupStatus};
use steamsift_core::loader::LoadEvent;
use tauri::Manager;
use tauri::ipc::Channel;

#[tauri::command]
fn app_version() -> &'static str {
    steamsift_core::VERSION
}

#[tauri::command]
fn setup_status() -> SetupStatus {
    app::setup_status()
}

#[tauri::command]
async fn save_api_key(key: String) -> Result<(), String> {
    app::save_api_key(&key).await
}

#[tauri::command]
fn save_family_token(paste: String) -> Result<Option<i64>, String> {
    app::save_family_token(&paste)
}

/// Starts a load; events stream to `on_event` until `finished`.
#[tauri::command]
async fn start_load(handle: tauri::AppHandle, on_event: Channel<LoadEvent>) -> Result<(), String> {
    let data_dir = handle.path().app_data_dir().map_err(|e| e.to_string())?;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let forward = tauri::async_runtime::spawn(async move {
        while let Some(event) = rx.recv().await {
            if on_event.send(event).is_err() {
                break; // the window is gone
            }
        }
    });
    let result = app::load(data_dir, tx).await;
    let _ = forward.await;
    result
}

/// Starts the desktop app.
///
/// # Panics
/// If the Tauri runtime fails to start; there is nothing useful to do then.
#[allow(clippy::expect_used)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            app_version,
            setup_status,
            save_api_key,
            save_family_token,
            start_load
        ])
        .run(tauri::generate_context!())
        .expect("error while running the SteamSift app");
}
