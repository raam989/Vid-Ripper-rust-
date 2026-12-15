//! The commands the UI can call (Tauri commands), grouped by topic.
//!
//! Important: commands that are not `async` run on the main (UI) thread. Anything that touches the
//! disk or the network (even a slow or unreachable NAS) runs on a background thread through the
//! `blocking` helper, so the window never freezes.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::Ordering;

use serde::Serialize;
use serde_json::{Value, json};
use tauri::ipc::Channel;
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};

use crate::settings::{self, Settings};
use crate::state::AppState;
use crate::{APP_VERSION, IS_DEV};
use crate::{history, icon, lock, media, merge, paths, player, queue, sponsor, system, tools, updater, window, ytdlp};

/// Slow work (touching the disk or network) on a background thread.
async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())
}

fn platform() -> &'static str {
    if cfg!(target_os = "macos") {
        "mac"
    } else if cfg!(windows) {
        "win"
    } else {
        "linux"
    }
}

// ---------- startup, settings, window ----------

/// Everything the UI needs to start, in one call.
#[derive(Serialize)]
pub struct Boot {
    version: &'static str,
    is_dev: bool,
    platform: &'static str,
    language: String,
    settings: Settings,
    appearance: system::Appearance,
    data_dir: String,
    /// downloads left unfinished last time (queue.json, validated)
    queue: Vec<Value>,
    history: Vec<Value>,
    thumb_dir: String,
}

#[tauri::command]
pub async fn boot(app: AppHandle) -> Result<Boot, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        Boot {
            version: APP_VERSION,
            is_dev: IS_DEV,
            platform: platform(),
            language: state.language.clone(),
            settings: state.settings.lock().unwrap().clone(),
            appearance: system::appearance(),
            data_dir: paths::app_data_dir().to_string_lossy().into_owned(),
            queue: queue::load(),
            history: state.history.lock().unwrap().clone(),
            thumb_dir: history::thumb_dir().to_string_lossy().into_owned(),
        }
    })
    .await
}

/// The UI sends only the changed keys; we validate, save and return the full validated settings.
/// (Validation also checks the download folder.)
#[tauri::command]
pub async fn update_settings(app: AppHandle, patch: Settings) -> Result<Settings, String> {
    blocking(move || app.state::<AppState>().update_settings(patch)).await
}

#[tauri::command]
pub async fn system_appearance() -> Result<system::Appearance, String> {
    blocking(system::appearance).await
}

/// The UI has loaded: now the window may appear.
#[tauri::command]
pub fn app_ready(win: WebviewWindow) {
    if window::background_mode() {
        return; // developer test: stays hidden, clicking the Dock icon shows it
    }
    let _ = win.show();
    let _ = win.set_focus();
}

/// Restart (after a language change). Running downloads and the player stop first.
#[tauri::command]
pub fn restart_app(app: AppHandle) {
    let state = app.state::<AppState>();
    state.quit_ok.store(true, Ordering::SeqCst);
    state.running.kill_all();
    player::PLAYER.close();
    window::save_now(&app);
    app.restart();
}

/// The UI reports how many downloads are running or waiting (used to ask on quit).
#[tauri::command]
pub fn set_unfinished(state: State<'_, AppState>, count: usize) {
    state.unfinished.store(count, Ordering::SeqCst);
}

/// Quit after the user confirmed.
#[tauri::command]
pub fn quit_app(app: AppHandle) {
    app.state::<AppState>().quit_ok.store(true, Ordering::SeqCst);
    window::save_now(&app);
    app.exit(0);
}

/// Whether to ask before quitting: a download is running or waiting, and quitting was not confirmed
/// yet. Then the UI asks (on the "quit-requested" event), and quit_app quits.
pub fn should_ask_quit(app: &AppHandle) -> bool {
    let state = app.state::<AppState>();
    let busy = state.unfinished.load(Ordering::SeqCst) + state.merging.load(Ordering::SeqCst);
    if state.quit_ok.load(Ordering::SeqCst) || busy == 0 {
        return false;
    }
    let _ = app.emit("quit-requested", ());
    true
}

// ---------- files and folders ----------

/// Only the folders from the list that still exist (only these show in the dropdown).
#[tauri::command]
pub async fn existing_dirs(dirs: Vec<String>) -> Result<Vec<String>, String> {
    blocking(move || dirs.into_iter().filter(|d| Path::new(d).is_dir()).collect()).await
}

/// Only the files from the list that still exist.
#[tauri::command]
pub async fn existing_files(paths: Vec<String>) -> Result<Vec<String>, String> {
    blocking(move || paths.into_iter().filter(|p| Path::new(p).is_file()).collect()).await
}

#[tauri::command]
pub async fn reveal_path(path: String) -> Result<Option<&'static str>, String> {
    blocking(move || tools::reveal_path(Path::new(&path))).await
}

/// Open the file with the system's default app.
#[tauri::command]
pub async fn open_default(path: String) -> bool {
    tauri_plugin_opener::open_path(&path, None::<&str>).is_ok()
}

/// Free space on the disk of the folder (bytes), or None if unavailable.
#[tauri::command]
pub async fn disk_free(path: String) -> Result<Option<u64>, String> {
    blocking(move || system::disk_free(Path::new(&path))).await
}

/// Whether the folder is writable (when choosing the temporary files folder).
#[tauri::command]
pub async fn dir_writable(path: String) -> Result<bool, String> {
    blocking(move || {
        let dir = Path::new(&path);
        let probe = dir.join(format!(".vr-write-test-{}", std::process::id()));
        let ok = dir.is_dir() && std::fs::write(&probe, b"").is_ok();
        let _ = std::fs::remove_file(&probe);
        ok
    })
    .await
}

/// The system temp folder (the default on the Temporary files card).
#[tauri::command]
pub fn temp_dir_default() -> String {
    std::env::temp_dir().to_string_lossy().into_owned()
}

/// Which external tools are available (the UI warns if one is missing).
#[derive(Serialize)]
pub struct ToolStatus {
    ytdlp: bool,
    ffmpeg: bool,
}

#[tauri::command]
pub async fn tool_status() -> Result<ToolStatus, String> {
    blocking(|| ToolStatus { ytdlp: tools::find_ytdlp().is_some(), ffmpeg: tools::find("ffmpeg").is_some() }).await
}

/// Browsers found on this computer for cookies (keys, see browsers.rs).
#[tauri::command]
pub async fn cookie_browsers() -> Result<Vec<&'static str>, String> {
    blocking(crate::browsers::installed).await
}

/// An unexpected UI error goes to the log (at most 50 per run, so a repeating error does not fill
/// it).
#[tauri::command]
pub fn log_ui_error(message: String) {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    if COUNT.fetch_add(1, Ordering::Relaxed) < 50 {
        let text: String = message.chars().take(4000).collect();
        std::thread::spawn(move || paths::log_error("felület", &text));
    }
}

// ---------- fetching and downloading ----------

/// Fetch the video's data; yt-dlp's messages come on the `on_message` channel.
#[tauri::command]
pub async fn fetch_info(app: AppHandle, fetch_id: String, url: String, on_message: Channel<String>) -> Result<ytdlp::VideoInfo, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let cookie = state.setting_str("cookie_browser", "Nincs");
        let style = state.setting_str("name_style", "date_title");
        ytdlp::fetch(&state.running, &fetch_id, &url, &cookie, &style, &on_message)
    })
    .await?
}

/// File name from a (playlist) video title, in the chosen style.
#[tauri::command]
pub fn build_basename(state: State<'_, AppState>, title: String, height: Option<i64>) -> String {
    let style = state.setting_str("name_style", "date_title");
    media::build_basename(&json!({"title": title}), height, false, &style)
}

/// Start a download. Returns the collision-free file name; progress arrives on the `events`
/// channel.
#[tauri::command]
pub async fn start_download(app: AppHandle, mut job: ytdlp::JobSpec, events: Channel<ytdlp::JobEvent>) -> Result<String, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        if !Path::new(&job.folder).is_dir() {
            return Err("folder".to_string());
        }
        // the name comes from the UI: it must not write outside the folder
        if !crate::queue::basename_ok(&job.basename) {
            return Err("basename".to_string());
        }
        if job.name_style.is_empty() {
            job.name_style = state.setting_str("name_style", "date_title");
        }
        let (id, folder, ext) = (job.id.clone(), job.folder.clone(), job.ext());
        // collision-free name, based on the files in the folder and the other running downloads
        // (for playlist videos the final name is decided at start, also with this)
        let make_unique = {
            let app = app.clone();
            move |base: &str| {
                let state = app.state::<AppState>();
                let mut taken = state.taken.lock().unwrap();
                let names: Vec<String> = taken
                    .iter()
                    .filter(|(k, (f, _))| **k != id && *f == folder)
                    .map(|(_, (_, n))| n.clone())
                    .collect();
                let name = media::unique_basename(Path::new(&folder), base, ext, &names);
                taken.insert(id.clone(), (folder.clone(), name.clone()));
                name
            }
        };
        job.basename = make_unique(&job.basename);
        let name = job.basename.clone();
        let app = app.clone();
        std::thread::spawn(move || {
            let id = job.id.clone();
            let state = app.state::<AppState>();
            ytdlp::run_job(&state.running, job, events, &make_unique);
            state.taken.lock().unwrap().remove(&id);
        });
        Ok(name)
    })
    .await?
}

// ---------- merge ----------

/// The files' data for the merge dialog (in order; None: not video or audio).
#[tauri::command]
pub async fn merge_probe(paths: Vec<String>) -> Result<Vec<Option<merge::InputInfo>>, String> {
    blocking(move || paths.iter().map(|p| merge::input_info(p)).collect()).await
}

/// What the merge will be (fast or re-encoding, size, format, error). Calculation only.
#[tauri::command]
pub fn merge_plan(inputs: Vec<merge::InputInfo>, scale: String, fade: bool) -> merge::Plan {
    merge::plan(&inputs, &scale, fade)
}

/// Merge events for the UI.
#[derive(Serialize, Clone)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum MergeEvent {
    Progress { pct: f64 },
    /// the reasons when re-encoding (empty for a fast merge)
    Plan { copy: bool, reasons: Vec<String> },
    Done { path: String, size: Option<u64>, duration: f64, thumb: Option<String> },
    Error { message: String },
    Cancelled,
}

/// Start a merge on a background thread; events come on the channel. `thumb`: thumbnail of the
/// merged file (the first video's); if missing, made from a frame of the merged file.
#[tauri::command]
pub fn start_merge(app: AppHandle, spec: merge::MergeSpec, thumb: Option<String>, events: Channel<MergeEvent>) {
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        state.merging.fetch_add(1, Ordering::SeqCst);
        let progress = |pct: f64| {
            let _ = events.send(MergeEvent::Progress { pct });
        };
        let on_plan = |p: &merge::Plan| {
            let _ = events.send(MergeEvent::Plan { copy: p.copy, reasons: p.reasons.clone() });
        };
        let event = match merge::run(&spec, &state.running, &on_plan, &progress) {
            Ok(done) => {
                let size = std::fs::metadata(&done.path).ok().map(|m| m.len());
                let thumb = thumb.or_else(|| {
                    let p = sponsor::probe(&done.path)?;
                    history::frame_thumb(&done.path, &p)
                });
                MergeEvent::Done { path: done.path.to_string_lossy().into_owned(), size, duration: done.duration, thumb }
            }
            Err(e) if e == "cancelled" => MergeEvent::Cancelled,
            Err(message) => MergeEvent::Error { message },
        };
        state.merging.fetch_sub(1, Ordering::SeqCst);
        let _ = events.send(event);
    });
}

/// Download outputs (these can be merged parts).
const PART_EXTS: [&str; 7] = ["mp4", "mkv", "webm", "mov", "m4v", "mp3", "m4a"];

/// Merge while downloading (if the separate videos were not asked for): delete the parts with the
/// subtitle files next to them, after a successful merge. Deletes existing files only. Returns the
/// number of deleted files.
#[tauri::command]
pub async fn delete_merge_parts(paths: Vec<String>) -> Result<usize, String> {
    blocking(move || {
        let mut n = 0;
        for p in &paths {
            let path = Path::new(p);
            // only downloaded video and audio files can be deleted this way (never other files)
            let media = path
                .extension()
                .is_some_and(|e| PART_EXTS.contains(&e.to_string_lossy().to_lowercase().as_str()));
            if media && path.is_file() && std::fs::remove_file(path).is_ok() {
                n += 1;
                if let (Some(dir), Some(stem)) = (path.parent(), path.file_stem()) {
                    media::delete_subtitle_files(dir, &stem.to_string_lossy());
                }
            }
        }
        n
    })
    .await
}

/// Cancel (fetch or download).
#[tauri::command]
pub fn cancel(state: State<'_, AppState>, id: String) {
    state.running.cancel(&id);
}

/// Live recording: stop and save.
#[tauri::command]
pub fn stop_live(state: State<'_, AppState>, id: String) {
    state.running.stop(&id);
}

/// The shared speed limit (bytes/s, None = off). `share`: how many downloads share it; `restart`:
/// running downloads that restart with the new limit.
#[tauri::command]
pub fn set_speed_limit(state: State<'_, AppState>, bytes_per_sec: Option<u64>, share: usize, restart: Vec<String>) {
    state.running.set_limit(bytes_per_sec, share, &restart);
}

/// Save the download queue (the UI calls it on every queue change). Deliberately not `async`:
/// non-async commands run in the order they arrive, so saves cannot swap order. The actual write
/// happens on the queue's own background thread (the UI does not freeze).
#[tauri::command]
pub fn save_queue(jobs: Vec<Value>) {
    queue::save_in_background(jobs);
}

/// When a failed download is deleted: remove its partial files (and subtitle files).
#[tauri::command]
pub async fn delete_partial(folder: String, basename: String, subs: bool) -> Result<usize, String> {
    blocking(move || {
        // with an empty or bad name the pattern would match other files in the folder: delete
        // nothing
        if !crate::queue::basename_ok(&basename) {
            return 0;
        }
        let folder = Path::new(&folder);
        let mut n = media::delete_partial_files(folder, &basename);
        if subs {
            n += media::delete_subtitle_files(folder, &basename);
        }
        n
    })
    .await
}

/// The video's SponsorBlock segments (category, start, end) for the Downloader summary.
#[tauri::command]
pub async fn sponsor_segments(video_id: String) -> Result<Vec<(String, f64, f64)>, String> {
    blocking(move || sponsor::fetch_segments(&video_id)).await
}

#[tauri::command]
pub async fn play_done_sound() -> bool {
    system::play_done_sound()
}

// ---------- history (Library) ----------

/// Add a finished download to the top of the history (unless history is turned off).
#[tauri::command]
pub async fn history_add(app: AppHandle, entry: Value) -> Result<Vec<Value>, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let cap = state.history_cap();
        let mut h = state.history.lock().unwrap();
        if cap != Some(0) {
            *h = history::add_entry(&h, entry, cap);
            history::save(&h);
        }
        history::prune_thumbs(&h, &history::thumb_dir());
        h.clone()
    })
    .await
}

/// Remove entries from the history (the files stay on disk).
#[tauri::command]
pub async fn history_remove(app: AppHandle, ids: Vec<String>) -> Result<Vec<Value>, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let mut h = state.history.lock().unwrap();
        h.retain(|e| !e.get("id").and_then(Value::as_str).is_some_and(|id| ids.iter().any(|x| x == id)));
        history::save(&h);
        history::prune_thumbs(&h, &history::thumb_dir());
        h.clone()
    })
    .await
}

/// History size: with a smaller value the oldest entries are removed.
#[tauri::command]
pub async fn history_set_limit(app: AppHandle, limit: Value) -> Result<Vec<Value>, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let mut patch = Settings::new();
        patch.insert("history_limit".into(), limit);
        state.update_settings(patch);
        let cap = state.history_cap();
        let mut h = state.history.lock().unwrap();
        if let Some(n) = cap
            && h.len() > n
        {
            h.truncate(n);
            history::save(&h);
        }
        history::prune_thumbs(&h, &history::thumb_dir());
        h.clone()
    })
    .await
}

/// Missing files and filled-in durations.
#[derive(Serialize)]
pub struct HistoryCheck {
    missing: Vec<String>,
    /// the updated list, if durations were filled in
    history: Option<Vec<Value>>,
}

#[tauri::command]
pub async fn history_check(app: AppHandle) -> Result<HistoryCheck, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let snapshot = state.history.lock().unwrap().clone();
        let result = {
            let mut probed = state.probed.lock().unwrap();
            history::check(&snapshot, &mut probed)
        };
        let mut updated = None;
        if !result.lengths.is_empty() {
            let mut h = state.history.lock().unwrap();
            if history::apply_lengths(&mut h, &result.lengths) {
                history::save(&h);
                updated = Some(h.clone());
            }
        }
        HistoryCheck { missing: result.missing, history: updated }
    })
    .await
}

/// New location of an entry's file ("Set location…"). Errors: "missing" (the chosen file is gone),
/// "duplicate" (the file already belongs to another entry), "entry" (no such entry).
#[tauri::command]
pub async fn history_relink(app: AppHandle, id: String, path: String) -> Result<Vec<Value>, String> {
    blocking(move || {
        if !Path::new(&path).is_file() {
            return Err("missing".to_string());
        }
        let state = app.state::<AppState>();
        let snapshot = state.history.lock().unwrap().clone();
        let pos = snapshot.iter().position(|e| e.get("id").and_then(Value::as_str) == Some(id.as_str())).ok_or("entry")?;
        let other = snapshot.iter().any(|e| {
            e.get("path").and_then(Value::as_str) == Some(path.as_str()) && e.get("id").and_then(Value::as_str) != Some(id.as_str())
        });
        if other {
            return Err("duplicate".to_string());
        }
        // get the duration (ffprobe) without the lock, then write it into the fresh list
        let mut entry = snapshot[pos].clone();
        history::relink(&mut entry, Path::new(&path));
        let mut h = state.history.lock().unwrap();
        if let Some(e) = h.iter_mut().find(|e| e.get("id").and_then(Value::as_str) == Some(id.as_str())) {
            *e = entry;
            history::save(&h);
        }
        Ok(h.clone())
    })
    .await?
}

/// The result for the UI: the search data and the updated list.
#[derive(Serialize)]
pub struct HistoryScan {
    result: history::ScanResult,
    history: Vec<Value>,
}

/// Search a folder with its subfolders for missing files; entries are updated with the
/// (unambiguous) files found. Progress: number of folders checked.
#[tauri::command]
pub async fn history_scan(app: AppHandle, dir: String, on_progress: Channel<usize>) -> Result<HistoryScan, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let snapshot = state.history.lock().unwrap().clone();
        let wanted = history::Wanted::from_history(&snapshot, |p| Path::new(p).exists());
        let taken: HashSet<String> = snapshot
            .iter()
            .filter_map(|e| e.get("path")?.as_str())
            .filter(|p| Path::new(p).exists())
            .map(String::from)
            .collect();
        history::SCAN_CANCEL.store(false, Ordering::Relaxed);
        let mut last = std::time::Instant::now();
        let result = history::scan_folder(Path::new(&dir), &wanted, &taken, &history::SCAN_CANCEL, |n| {
            if last.elapsed().as_millis() >= 150 {
                last = std::time::Instant::now();
                let _ = on_progress.send(n);
            }
        });
        // data of the found files (size, duration) without the lock, then write them into the fresh
        // list
        let mut updated: HashMap<String, Value> = HashMap::new();
        for (id, path) in &result.found {
            if let Some(e) = snapshot.iter().find(|e| e.get("id").and_then(Value::as_str) == Some(id.as_str())) {
                let mut e = e.clone();
                history::relink(&mut e, Path::new(path));
                updated.insert(id.clone(), e);
            }
        }
        let mut h = state.history.lock().unwrap();
        if !updated.is_empty() {
            for e in h.iter_mut() {
                if let Some(new) = e.get("id").and_then(Value::as_str).and_then(|id| updated.get(id)) {
                    *e = new.clone();
                }
            }
            history::save(&h);
        }
        HistoryScan { result, history: h.clone() }
    })
    .await
}

/// The result of "Add video…".
#[derive(Serialize)]
pub struct AddLocal {
    history: Vec<Value>,
    /// ids of the new entries
    added: Vec<String>,
    /// were already in the Library
    already: Vec<String>,
    /// not video or audio (or not readable)
    failed: Vec<String>,
    /// number of old entries removed because of the Library size
    dropped: usize,
}

/// Add files to the Library (no download). ffprobe and thumbnail for each file; progress: (done,
/// total). Error ("disabled") if the Library is turned off.
#[tauri::command]
pub async fn history_add_local(app: AppHandle, paths: Vec<String>, on_progress: Channel<(usize, usize)>) -> Result<AddLocal, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let cap = state.history_cap();
        if cap == Some(0) {
            return Err("disabled".to_string());
        }
        let known: HashSet<String> = state.history.lock().unwrap().iter().filter_map(|e| Some(e.get("path")?.as_str()?.to_string())).collect();
        let mut seen = HashSet::new();
        let (mut entries, mut already, mut failed) = (Vec::new(), Vec::new(), Vec::new());
        let now = history::now_iso();
        for (i, path) in paths.iter().enumerate() {
            let _ = on_progress.send((i, paths.len()));
            if !seen.insert(path.clone()) {
                continue;
            }
            if known.contains(path) {
                already.push(path.clone());
            } else if !Path::new(path).is_file() {
                failed.push(path.clone());
            } else {
                match history::local_entry(Path::new(path), &now) {
                    Ok(e) => entries.push(e),
                    Err(_) => failed.push(path.clone()),
                }
            }
        }
        let _ = on_progress.send((paths.len(), paths.len()));
        let mut h = state.history.lock().unwrap();
        let before = h.len();
        let mut added = Vec::new();
        // in reverse order, so the first chosen ends up on top
        for mut e in entries.into_iter().rev() {
            let id = history::new_entry_id();
            e["id"] = json!(id);
            *h = history::add_entry(&h, e, None);
            added.push(id);
        }
        added.reverse();
        let total = h.len();
        if let Some(n) = cap {
            h.truncate(n);
        }
        // of the removed ones, the ones just added do not count (they are at the front)
        let dropped = total.saturating_sub(h.len()).min(before);
        if !added.is_empty() {
            history::save(&h);
            history::prune_thumbs(&h, &history::thumb_dir());
        }
        Ok(AddLocal { history: h.clone(), added, already, failed, dropped })
    })
    .await?
}

/// Stop the running search.
#[tauri::command]
pub fn history_scan_cancel() {
    history::SCAN_CANCEL.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Download the thumbnail and save it to thumbs/; returns the file name.
#[tauri::command]
pub async fn save_thumb(url: String) -> Result<Option<String>, String> {
    blocking(move || history::save_thumb_from_url(&url)).await
}

// ---------- playback ----------

/// The player's volume and the saved window position (if it is on screen).
fn player_prefs(app: &AppHandle, audio: bool) -> (f64, Option<String>) {
    let state = app.state::<AppState>();
    let (volume, geometry) = {
        let s = state.settings.lock().unwrap();
        let vol = s.get("player_volume").and_then(Value::as_f64).unwrap_or(1.0);
        let key = if audio { "player_geom_audio" } else { "player_geom_video" };
        (vol, s.get(key).and_then(Value::as_str).map(String::from))
    };
    let screen = app
        .get_webview_window("main")
        .and_then(|w| w.current_monitor().ok().flatten())
        .map(|m| {
            let z = m.size().to_logical::<f64>(m.scale_factor());
            (z.width as i64, z.height as i64)
        })
        .unwrap_or((1920, 1080));
    (volume, geometry.and_then(|g| player::usable_geometry(&g, screen.0, screen.1)))
}

/// Start mpv: remember volume changes and report an early failed exit.
fn start_player(app: &AppHandle, opts: player::PlayOptions) -> Result<(), String> {
    let (app_vol, app_exit, app_stream) = (app.clone(), app.clone(), app.clone());
    let stream = opts.stream.is_some();
    player::play(
        opts,
        move |v| {
            // remember the volume (the next playback starts with it)
            let state = app_vol.state::<AppState>();
            let mut s = state.settings.lock().unwrap();
            s.insert("player_volume".into(), json!(v));
            settings::save(&s);
        },
        move |code, detail| {
            let _ = app_exit.emit("mpv-failed", json!({"code": code, "detail": detail, "stream": stream}));
        },
        // online playback: "playing" once the picture started, "ended" if mpv quit before
        move |playing| {
            let _ = app_stream.emit("stream-state", if playing { "playing" } else { "ended" });
        },
    )
}

/// Online playback (no download): mpv fetches the video with yt-dlp, in the chosen resolution, with
/// the configured cookies. SponsorBlock segments show as chapters, and with `skip` the player skips
/// them. Err("mpv"): no mpv; Err("ytdlp"): no yt-dlp.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
pub async fn play_stream(
    app: AppHandle,
    url: String,
    referer: Option<String>,
    title: String,
    height: Option<i64>,
    audio: bool,
    hdr: bool,
    clip: Option<(f64, f64)>,
    sub: Option<String>,
    segments: Vec<player::Segment>,
    skip: bool,
) -> Result<(), String> {
    blocking(move || {
        let ytdlp = tools::find_ytdlp().ok_or("ytdlp")?;
        let cookie = app.state::<AppState>().settings.lock().unwrap()
            .get("cookie_browser").and_then(Value::as_str).unwrap_or("Nincs").to_string();
        let mut raw = player::raw_options(&tools::ytdlp_base_args(&ytdlp, &cookie));
        if let Some(r) = &referer {
            raw.push(format!("add-headers=Referer:{r}"));
        }
        // subtitles: yt-dlp fetches them, mpv selects them by language
        let slang = sub.as_ref().map(|s| s.strip_prefix("auto:").unwrap_or(s).to_string());
        if let (Some(s), false) = (&sub, audio) {
            let auto = s.starts_with("auto:");
            raw.push(if auto { "write-auto-subs=".into() } else { "write-subs=".into() });
            raw.push(format!("sub-langs={}", slang.clone().unwrap_or_default()));
        }
        let stream = player::Stream {
            ytdlp,
            format: ytdlp::stream_format(height, audio, hdr),
            raw,
            start: clip.map(|c| c.0),
            end: clip.map(|c| c.1),
            slang: if audio { None } else { slang },
            segments,
            skip,
        };
        let (volume, geometry) = player_prefs(&app, audio);
        start_player(&app, player::PlayOptions { path: &url, title: &title, audio_only: audio, volume, geometry, stream: Some(stream) })
    })
    .await?
}

/// Play with mpv. Err("missing"): file not found; Err("noaccess:..."): not readable (e.g. NAS
/// permission); Err("mpv"): not installed.
#[tauri::command]
pub async fn play_mpv(app: AppHandle, path: String, title: String, audio: bool) -> Result<(), String> {
    blocking(move || {
        if !Path::new(&path).is_file() {
            return Err("missing".to_string());
        }
        // is the file readable: on a network drive (NAS) macOS may require a permission; without it
        // the file is visible but cannot be opened, so we show a clear message
        let readable = (|| -> std::io::Result<()> {
            use std::io::Read;
            let mut buf = [0u8; 1];
            let _read = std::fs::File::open(&path)?.read(&mut buf)?;
            Ok(())
        })();
        if let Err(e) = readable {
            paths::log_error("play_mpv olvasás", &e.to_string());
            return Err(format!("noaccess:{e}"));
        }
        let (volume, geometry) = player_prefs(&app, audio);
        start_player(&app, player::PlayOptions { path: &path, title: &title, audio_only: audio, volume, geometry, stream: None })
    })
    .await?
}

/// Name of the system's default player for the file type (e.g. "QuickTime Player").
#[tauri::command]
pub async fn default_player_name(path: String) -> Result<Option<String>, String> {
    blocking(move || player::default_player_name(&path)).await
}

// ---------- updating yt-dlp and deno ----------

/// The latest release of an updatable tool (yt-dlp, deno).
#[derive(serde::Serialize)]
pub struct ToolLatest {
    /// the latest version ("" if the lookup failed)
    latest: String,
    /// whether it is newer than the one in use
    newer: bool,
}

/// A tool for updating: key, latest-version lookup and the version in use.
type ToolCheck = (&'static str, fn() -> Result<String, String>, fn() -> String);

fn ytdlp_current() -> String {
    updater::versions().current
}

/// Latest yt-dlp and deno releases. Checked separately, so one failing does not block the other;
/// Err only if both fail (no internet).
#[tauri::command]
pub async fn tools_latest() -> Result<HashMap<&'static str, ToolLatest>, String> {
    blocking(|| {
        let checks: [ToolCheck; 2] = [
            ("ytdlp", updater::latest_version, ytdlp_current),
            ("deno", updater::deno_latest, updater::deno_current),
        ];
        let mut out = HashMap::new();
        let mut errors = Vec::new();
        for (key, latest, current) in checks {
            match latest() {
                Ok(latest) => {
                    let newer = updater::is_newer(&latest, &current());
                    out.insert(key, ToolLatest { latest, newer });
                }
                Err(e) => {
                    errors.push(e);
                    out.insert(key, ToolLatest { latest: String::new(), newer: false });
                }
            }
        }
        if errors.len() == checks.len() { Err(errors.join("; ")) } else { Ok(out) }
    })
    .await?
}

/// Versions of the yt-dlp and deno in use ("" if missing).
#[tauri::command]
pub async fn tool_versions() -> Result<HashMap<&'static str, String>, String> {
    blocking(|| HashMap::from([("ytdlp", ytdlp_current()), ("deno", updater::deno_current())])).await
}

/// Download and install the given version of yt-dlp ("ytdlp") or deno ("deno"); progress
/// (downloaded, total bytes) on the channel. Returns the installed version.
#[tauri::command]
pub async fn tool_install(tool: String, version: String, on_progress: Channel<(u64, u64)>) -> Result<String, String> {
    blocking(move || {
        let last = std::cell::Cell::new(std::time::Instant::now() - std::time::Duration::from_secs(1));
        let progress = |done: u64, total: u64| {
            if last.get().elapsed() > std::time::Duration::from_millis(200) || done == total {
                last.set(std::time::Instant::now());
                let _ = on_progress.send((done, total));
            }
        };
        match tool.as_str() {
            "ytdlp" => updater::install(&version, &progress),
            "deno" => updater::install_deno(&version, &progress),
            _ => Err(format!("ismeretlen eszköz: {tool}")),
        }
    })
    .await?
}

/// The latest public release, if newer than this one (checked once at startup).
#[tauri::command]
pub async fn app_latest_release() -> Result<Option<String>, String> {
    blocking(updater::app_update_available).await
}

// ---------- password protection ----------

/// Set or change the password: only the salted hash goes into the settings.
#[tauri::command]
pub async fn lock_set(app: AppHandle, password: String) -> Result<Settings, String> {
    if password.chars().count() < lock::LOCK_MIN_LEN {
        return Err("short".into());
    }
    blocking(move || {
        let lock = lock::make_lock(&password);
        let state = app.state::<AppState>();
        let mut s = state.settings.lock().unwrap();
        s.insert("history_lock".into(), lock);
        settings::save(&s);
        s.clone()
    })
    .await
}

/// Is the password correct (runs on a background thread because of the 200,000 rounds).
#[tauri::command]
pub async fn lock_check(app: AppHandle, password: String) -> Result<bool, String> {
    let stored = app.state::<AppState>().settings.lock().unwrap().get("history_lock").cloned();
    match stored {
        Some(l) if !l.is_null() => blocking(move || lock::check_lock(&l, &password)).await,
        _ => Ok(false),
    }
}

/// Turn the protection off (the UI calls it after checking the password).
#[tauri::command]
pub async fn lock_clear(app: AppHandle) -> Result<Settings, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        let mut s = state.settings.lock().unwrap();
        s.insert("history_lock".into(), Value::Null);
        settings::save(&s);
        s.clone()
    })
    .await
}

/// Forgotten password: history and thumbnails are deleted, protection is turned off.
#[tauri::command]
pub async fn lock_reset(app: AppHandle) -> Result<Settings, String> {
    blocking(move || {
        let state = app.state::<AppState>();
        {
            let mut h = state.history.lock().unwrap();
            h.clear();
            history::save(&h);
            history::prune_thumbs(&h, &history::thumb_dir());
        }
        let mut s = state.settings.lock().unwrap();
        s.insert("history_lock".into(), Value::Null);
        settings::save(&s);
        s.clone()
    })
    .await
}

// ---------- icon ----------

/// The theme icon for the window (Windows, Linux) and the Dock (Mac).
#[tauri::command]
pub async fn set_theme_icon(app: AppHandle, style: String) -> Result<(), String> {
    let img = blocking(move || icon::theme_icon(&style)).await?;
    if let Some(win) = app.get_webview_window("main") {
        let small = image::imageops::resize(&img, 256, 256, image::imageops::FilterType::Lanczos3);
        let (w, h) = small.dimensions();
        let _ = win.set_icon(tauri::image::Image::new_owned(small.into_raw(), w, h));
    }
    #[cfg(target_os = "macos")]
    {
        let png = icon::png_bytes(&img, 512);
        let _ = app.run_on_main_thread(move || icon::set_dock_icon(&png));
    }
    Ok(())
}

/// The theme icon as a data: URL (for the About window).
#[tauri::command]
pub async fn app_icon_png(style: String) -> Result<String, String> {
    blocking(move || icon::png_data_url(&icon::theme_icon(&style), 192)).await
}
