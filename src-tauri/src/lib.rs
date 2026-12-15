//! Vid-Ripper (Rust/Tauri). The UI lives in src/ (Svelte), this is the backend.
//!
//! Modules:
//! - `commands`: commands the UI can call
//! - `state`: shared app state; `window`: main window and Mac menu
//! - `settings`, `history`, `queue`, `lock`: saved data (same format as the Python version)
//! - `ytdlp`, `media`, `sponsor`: fetching, downloading, post-processing
//! - `merge`: merging videos into one file
//! - `player`, `tools`, `system`, `paths`, `updater`, `icon`: playback, external tools, platform
//!   code, data folder, yt-dlp and app updates, icon
//! - `selftest`: the `--selftest` flag (checks a build)

mod browsers;
mod commands;
mod history;
mod icon;
mod lock;
mod media;
mod merge;
mod paths;
mod player;
mod queue;
mod selftest;
mod settings;
mod sponsor;
mod state;
mod system;
mod tools;
mod updater;
mod window;
mod ytdlp;

use std::time::Duration;

use serde_json::Value;
use tauri::{Manager, RunEvent, WindowEvent};

use state::AppState;

/// The app's version. "-dev" marks the developer build.
pub const APP_VERSION: &str = "6.1";
/// The developer build is a separate app: another name, its own data folder.
pub const IS_DEV: bool = const_contains(APP_VERSION, "-dev");
pub const APP_NAME: &str = if IS_DEV { "Vid-Ripper Dev" } else { "Vid-Ripper" };

/// `str::contains` at compile time (the normal one cannot be called in a const yet).
const fn const_contains(hay: &str, needle: &str) -> bool {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    let mut i = 0;
    while i + n.len() <= h.len() {
        let mut j = 0;
        while j < n.len() && h[i + j] == n[j] {
            j += 1;
        }
        if j == n.len() {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // an unexpected error (panic) on any thread also goes to the log (the Windows app has no
    // console, so it would be lost otherwise)
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current().name().unwrap_or("?").to_string();
        paths::log_error(&format!("pánik ({thread})"), &info.to_string());
        default_hook(info);
    }));
    let settings = settings::load();
    let language = match settings.get("language").and_then(Value::as_str) {
        Some(code @ ("hu" | "en" | "de")) => code.to_string(),
        _ => system::system_language(),
    };
    let history = history::load(history::history_cap(settings.get("history_limit").unwrap_or(&Value::Null)));
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(AppState::new(settings, language, history))
        .invoke_handler(tauri::generate_handler![
            // startup, settings, window
            commands::boot,
            commands::update_settings,
            commands::system_appearance,
            commands::app_ready,
            commands::log_ui_error,
            commands::restart_app,
            commands::set_unfinished,
            commands::quit_app,
            // files and folders
            commands::existing_dirs,
            commands::existing_files,
            commands::reveal_path,
            commands::open_default,
            commands::disk_free,
            commands::dir_writable,
            commands::temp_dir_default,
            commands::tool_status,
            commands::cookie_browsers,
            // fetching and downloading
            commands::fetch_info,
            commands::build_basename,
            commands::start_download,
            commands::cancel,
            commands::stop_live,
            commands::set_speed_limit,
            commands::save_queue,
            commands::delete_partial,
            commands::sponsor_segments,
            commands::play_done_sound,
            // history
            commands::history_add,
            commands::history_remove,
            commands::history_set_limit,
            commands::history_check,
            commands::history_relink,
            commands::history_scan,
            commands::history_scan_cancel,
            commands::history_add_local,
            // merging
            commands::merge_probe,
            commands::merge_plan,
            commands::start_merge,
            commands::delete_merge_parts,
            commands::save_thumb,
            // playback
            commands::play_mpv,
            commands::play_stream,
            commands::default_player_name,
            // updates
            commands::tools_latest,
            commands::tool_versions,
            commands::tool_install,
            commands::app_latest_release,
            // password protection
            commands::lock_set,
            commands::lock_check,
            commands::lock_clear,
            commands::lock_reset,
            // icon
            commands::set_theme_icon,
            commands::app_icon_png,
        ])
        .setup(|app| {
            // when started in the background on Mac the app does not become active (does not come
            // to the front); clicking the Dock icon shows the hidden window (see RunEvent::Reopen)
            #[cfg(target_os = "macos")]
            if window::background_mode() {
                let _ = app.handle().hide();
            }
            let resource_dir = app.path().resource_dir().ok();
            if let Some(dir) = &resource_dir {
                tools::set_resource_dir(dir.clone());
            }
            // --selftest: print which tools would be used and exit without a window
            if selftest::requested() {
                std::process::exit(selftest::run(resource_dir.as_deref()));
            }
            // the UI may read the thumbnail folder (asset:// URLs)
            let _ = app.asset_protocol_scope().allow_directory(history::thumb_dir(), false);
            #[cfg(target_os = "macos")]
            {
                let lang = app.state::<AppState>().language.clone();
                window::setup_mac_menu(app.handle(), &lang)?;
            }
            let win = window::create_main_window(app.handle())?;
            // clean up temp folders of downloads left unfinished earlier
            let temp_dir = app.state::<AppState>().settings.lock().unwrap().get("temp_dir").and_then(Value::as_str).map(String::from);
            std::thread::spawn(move || ytdlp::cleanup_old_temp(temp_dir.as_deref()));
            // if the UI never reports ready, show the window anyway
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(3));
                if !window::background_mode() {
                    let _ = win.show();
                }
            });
            Ok(())
        })
        .on_window_event(|win, event| match event {
            WindowEvent::Moved(_) | WindowEvent::Resized(_) if win.label() == "main" => {
                window::remember_geometry(win.app_handle());
            }
            WindowEvent::CloseRequested { api, .. } if win.label() == "main" => {
                if commands::should_ask_quit(win.app_handle()) {
                    api.prevent_close();
                } else {
                    window::save_now(win.app_handle());
                }
            }
            _ => {}
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|handle, event| {
        // on Mac, clicking the Dock icon shows the hidden window (after a background start)
        #[cfg(target_os = "macos")]
        if let RunEvent::Reopen { .. } = &event
            && let Some(win) = handle.get_webview_window("main")
        {
            let _ = win.show();
            let _ = win.set_focus();
        }
        // on Mac Cmd+Q (and Quit in the Dock) lands here: ask first if downloads are running
        if let RunEvent::ExitRequested { api, code, .. } = &event
            && code.is_none()
            && commands::should_ask_quit(handle)
        {
            api.prevent_exit();
        }
        if let RunEvent::Exit = event {
            let state = handle.state::<AppState>();
            // on exit no download (or the ffmpeg it started) may keep running
            state.running.kill_all();
            player::PLAYER.close();
            settings::save(&state.settings.lock().unwrap());
        }
    });
}
