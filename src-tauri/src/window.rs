//! The main window: created with the saved size and position, position saving, the Mac app menu,
//! and starting in the background during development.

use serde_json::{Value, json};
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

use crate::settings;
use crate::state::AppState;
use crate::APP_NAME;

/// Background start during development (VIDRIPPER_BACKGROUND=1): the window does not jump to the
/// front or take focus.
pub fn background_mode() -> bool {
    std::env::var("VIDRIPPER_BACKGROUND").is_ok_and(|v| v == "1")
}

/// Size and position of the main window as "WxH+X+Y" (logical pixels, like in Tk).
fn current_geometry(win: &WebviewWindow) -> Option<String> {
    if win.is_minimized().unwrap_or(false) || win.is_fullscreen().unwrap_or(false) {
        return None;
    }
    let scale = win.scale_factor().ok()?;
    let size = win.inner_size().ok()?.to_logical::<f64>(scale);
    let pos = win.outer_position().ok()?.to_logical::<f64>(scale);
    Some(format!(
        "{}x{}+{}+{}",
        size.width.round() as i64,
        size.height.round() as i64,
        pos.x.round() as i64,
        pos.y.round() as i64
    ))
}

/// Put the current window position into the settings (not saved; saved on quit).
pub fn remember_geometry(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main")
        && let Some(geo) = current_geometry(&win)
    {
        let state = app.state::<AppState>();
        state.settings.lock().unwrap().insert("geometry".into(), json!(geo));
    }
}

/// Save the settings together with the current window position.
pub fn save_now(app: &AppHandle) {
    remember_geometry(app);
    let state = app.state::<AppState>();
    settings::save(&state.settings.lock().unwrap());
}

/// Is the point on any screen (the saved position may be off screen if a display was disconnected).
fn on_some_monitor(app: &AppHandle, x: f64, y: f64) -> bool {
    let Ok(monitors) = app.available_monitors() else { return true };
    monitors.iter().any(|m| {
        let s = m.scale_factor();
        let p = m.position().to_logical::<f64>(s);
        let z = m.size().to_logical::<f64>(s);
        // the top left of the title bar must be on screen
        x + 100.0 >= p.x && x < p.x + z.width - 100.0 && y >= p.y && y < p.y + z.height - 50.0
    })
}

/// The main window with the saved size and position; it starts hidden and the UI reports when ready
/// (so it does not flash empty).
pub fn create_main_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    let geo = {
        let state = app.state::<AppState>();
        let s = state.settings.lock().unwrap();
        s.get("geometry").and_then(Value::as_str).and_then(settings::valid_geometry)
    };
    let (mut w, mut h) = settings::DEFAULT_SIZE;
    let mut pos = None;
    if let Some((gw, gh, gx, gy)) = geo
        && on_some_monitor(app, gx as f64, gy as f64)
    {
        (w, h) = (gw, gh);
        pos = Some((gx as f64, gy as f64));
    }
    let mut builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
        .title(APP_NAME)
        .inner_size(w as f64, h as f64)
        .min_inner_size(settings::MIN_SIZE.0 as f64, settings::MIN_SIZE.1 as f64)
        .visible(false)
        .focused(!background_mode())
        // dropped links (and .webloc/.url files) are handled by the UI (HTML drag & drop)
        .disable_drag_drop_handler();
    builder = match pos {
        Some((x, y)) => builder.position(x, y),
        None => builder.center(),
    };
    let win = builder.build()?;
    // if the builder moved it because of the screen bounds, the saved position wins
    if let Some((x, y)) = pos {
        let _ = win.set_position(LogicalPosition::new(x, y));
        let _ = win.set_size(LogicalSize::new(w as f64, h as f64));
    }
    Ok(win)
}

/// The Mac app menu: About, Settings… (Cmd+,), the usual items, Edit (cut, copy and paste in text
/// fields work through it) and Window. "Close" (Cmd+W) is left out on purpose: it closes popups,
/// not the main window.
#[cfg(target_os = "macos")]
pub fn setup_mac_menu(app: &AppHandle, language: &str) -> tauri::Result<()> {
    use tauri::Emitter;
    use tauri::menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder};
    let (about, settings, edit, window) = match language {
        "en" => (format!("About {APP_NAME}"), "Settings…", "Edit", "Window"),
        "de" => (format!("Über {APP_NAME}"), "Einstellungen…", "Bearbeiten", "Fenster"),
        _ => (format!("{APP_NAME} névjegye"), "Beállítások…", "Szerkesztés", "Ablak"),
    };
    let about = MenuItemBuilder::with_id("about", about).build(app)?;
    let settings = MenuItemBuilder::with_id("settings", settings).accelerator("Cmd+,").build(app)?;
    let app_menu = SubmenuBuilder::new(app, APP_NAME)
        .item(&about)
        .separator()
        .item(&settings)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;
    let edit = SubmenuBuilder::new(app, edit).undo().redo().separator().cut().copy().paste().select_all().build()?;
    let window = SubmenuBuilder::new(app, window).minimize().maximize().build()?;
    let menu = MenuBuilder::new(app).items(&[&app_menu, &edit, &window]).build()?;
    app.set_menu(menu)?;
    // the menu items open in the UI (About window, Settings page)
    app.on_menu_event(|app, e| {
        let _ = app.emit("menu", e.id().0.clone());
        if let Some(win) = app.get_webview_window("main") {
            let _ = win.show();
            let _ = win.set_focus();
        }
    });
    Ok(())
}
