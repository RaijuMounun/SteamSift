//! Thin Tauri shell: typed commands, the windows, and the Steam login window. No logic here
//! (spec 001); everything else is in `steamsift_core::app`.

use std::time::Duration;
use steamsift_core::app::{self, SetupStatus};
use steamsift_core::loader::LoadEvent;
use steamsift_core::sources::family::{self, FamilyToken};
use tauri::ipc::Channel;
use tauri::webview::PageLoadEvent;
use tauri::{AppHandle, Emitter, Manager, Url, WebviewUrl, WebviewWindowBuilder};

const LOGIN_WINDOW: &str = "steam-login";
/// Each renewal window gets its own label: a closing one may still hold the previous label.
static RENEW_COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Sent to the main window when the user finished logging in.
const LOGIN_EVENT: &str = "steam-login";
const RENEW_TIMEOUT: Duration = Duration::from_secs(20);
const RENEW_POLL: Duration = Duration::from_millis(500);

#[tauri::command]
fn app_version() -> &'static str {
    steamsift_core::VERSION
}

#[tauri::command]
async fn setup_status(app: AppHandle) -> SetupStatus {
    let token = session_token(&app).await;
    app::setup_status(token.as_ref())
}

#[tauri::command]
async fn save_api_key(key: String) -> Result<(), String> {
    app::save_api_key(&key).await
}

#[tauri::command]
fn delete_api_key() -> Result<(), String> {
    app::delete_api_key()
}

/// Opens Steam's own login page in a separate window that can only show Steam's sites and has
/// no access to SteamSift's commands (spec 002 revision 1).
#[tauri::command]
async fn open_steam_login(app: AppHandle) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(LOGIN_WINDOW) {
        return window.set_focus().map_err(|e| e.to_string());
    }
    let url = Url::parse(family::LOGIN_URL).map_err(|e| e.to_string())?;
    WebviewWindowBuilder::new(&app, LOGIN_WINDOW, WebviewUrl::External(url))
        .title("Steam'e giriş")
        .inner_size(560.0, 760.0)
        .on_navigation(|url| family::is_steam_url(url.as_str()))
        .on_page_load(|webview, payload| {
            // Steam goes on to the family page after a successful login.
            if payload.event() == PageLoadEvent::Finished
                && payload
                    .url()
                    .path()
                    .starts_with("/account/familymanagement")
            {
                let _ = webview.app_handle().emit(LOGIN_EVENT, ());
                let _ = webview.close();
            }
        })
        .build()
        .map_err(|e| e.to_string())?;
    Ok(())
}

/// Forgets the Steam session: clears the saved browser data of SteamSift's windows.
#[tauri::command]
async fn steam_logout(app: AppHandle) -> Result<(), String> {
    let main = app.get_webview_window("main").ok_or("no main window")?;
    main.clear_all_browsing_data().map_err(|e| e.to_string())
}

/// Starts a load; events stream to `on_event` until `finished`.
#[tauri::command]
async fn start_load(app: AppHandle, on_event: Channel<LoadEvent>) -> Result<(), String> {
    let data_dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let forward = tauri::async_runtime::spawn(async move {
        while let Some(event) = rx.recv().await {
            if on_event.send(event).is_err() {
                break; // the window is gone
            }
        }
    });
    // The token is renewed while the cache and local files are already loading.
    let result = app::load(data_dir, family_token(&app), tx).await;
    let _ = forward.await;
    result
}

/// The access token in the login session's cookie, if logged in. All SteamSift windows share
/// one browser profile, so the main window can read it. Reading cookies on the main thread
/// deadlocks on Windows, so it runs on a blocking thread.
async fn session_token(app: &AppHandle) -> Option<FamilyToken> {
    let main = app.get_webview_window("main")?;
    let url = Url::parse(family::STORE_URL).ok()?;
    let cookies = tauri::async_runtime::spawn_blocking(move || main.cookies_for_url(url))
        .await
        .ok()?
        .ok()?;
    cookies
        .iter()
        .find(|c| c.name() == family::SESSION_COOKIE)
        .and_then(|c| family::token_from_session_cookie(c.value()))
}

/// A usable token: the session's own, or a renewed one when it has expired. Renewal loads a
/// Steam page in a hidden window; Steam's site renews the session itself.
async fn family_token(app: &AppHandle) -> Option<FamilyToken> {
    let token = session_token(app).await?;
    if app::token_is_fresh(&token) {
        return Some(token);
    }
    match renew_session(app).await {
        Ok(renewed) => Some(renewed),
        Err(e) => {
            eprintln!("Steam session renewal failed: {e}");
            // The loader reports the expired token and serves the family list from the cache.
            Some(token)
        }
    }
}

/// One renewal at a time; a second caller waits and then finds the fresh token.
static RENEWING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn renew_session(app: &AppHandle) -> Result<FamilyToken, String> {
    let _one_at_a_time = RENEWING.lock().await;
    if let Some(token) = session_token(app).await.filter(app::token_is_fresh) {
        return Ok(token);
    }
    let url = Url::parse(family::RENEW_URL).map_err(|e| e.to_string())?;
    let n = RENEW_COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let label = format!("steam-renew-{n}");
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::External(url))
        .visible(false)
        .on_navigation(|url| family::is_steam_url(url.as_str()))
        .build()
        .map_err(|e| e.to_string())?;
    // Steam renews the session through redirects and page scripts; wait until the cookie
    // really holds a fresh token, not just until the first page has loaded.
    let renewed = tokio::time::timeout(RENEW_TIMEOUT, async {
        loop {
            tokio::time::sleep(RENEW_POLL).await;
            if let Some(token) = session_token(app).await.filter(app::token_is_fresh) {
                return token;
            }
        }
    })
    .await;
    let _ = window.close();
    renewed.map_err(|_| "Steam did not renew the session in time".to_owned())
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
            delete_api_key,
            open_steam_login,
            steam_logout,
            start_load
        ])
        .run(tauri::generate_context!())
        .expect("error while running the SteamSift app");
}
