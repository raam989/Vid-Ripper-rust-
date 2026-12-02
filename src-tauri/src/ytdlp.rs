//! Running yt-dlp as a separate program: fetching info (-J) and downloading with progress.
//!
//! The Python version used yt-dlp as a library; here it runs as a process and its output is read
//! line by line. Every process starts in its own group, so cancelling also stops the ffmpeg started
//! by yt-dlp.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use serde::Serialize;
use serde_json::Value;
use tauri::ipc::Channel;

use crate::media;
use crate::paths::log_error;
use crate::system::quiet_command;
use crate::tools;
use crate::IS_DEV;

pub const PLAYLIST_MAX: u32 = 100;
const TEMP_DIR_NAME: &str = if IS_DEV { "Vid-Ripper-Rust-Dev-temp" } else { "Vid-Ripper-temp" };
const PROGRESS_PREFIX: &str = "VRP ";
const FILE_PREFIX: &str = "VRF ";
const ID_PREFIX: &str = "VRI ";

/// Running processes (fetches and downloads), so they can be cancelled and none is left running on
/// quit. The key is the id of the fetch or download.
#[derive(Default)]
pub struct Running {
    pids: Mutex<HashMap<String, u32>>,
    cancelled: Mutex<HashMap<String, Arc<AtomicBool>>>,
    /// cancelled tasks: a cancel is "sticky", it also applies if it arrives between two processes
    /// (e.g. during a restart for the speed limit), until the task ends
    cancelled_jobs: Mutex<std::collections::HashSet<String>>,
    /// "Stop and save" for live recordings (not a cancel: the recorded part is kept)
    stopped: Mutex<std::collections::HashSet<String>>,
    /// downloads restarting because of the speed limit (they continue the partial file)
    restarting: Mutex<std::collections::HashSet<String>>,
    /// the shared speed limit in bytes/s (0: none), and how many parts it is split into
    limit: std::sync::atomic::AtomicU64,
    share: std::sync::atomic::AtomicUsize,
}

impl Running {
    pub(crate) fn add(&self, key: &str, pid: u32) -> Arc<AtomicBool> {
        // add the flag and the process first, check for a cancel only after that: a cancel arriving
        // meanwhile is either seen here or finds the flag (it cannot slip through)
        let flag = Arc::new(AtomicBool::new(false));
        self.cancelled.lock().unwrap().insert(key.into(), flag.clone());
        self.pids.lock().unwrap().insert(key.into(), pid);
        if self.is_cancelled(key) {
            // the cancel came between the previous process and this one (or just now): do not run
            // this one either
            flag.store(true, Ordering::SeqCst);
            tools::kill_tree(pid);
        }
        flag
    }

    /// Was the task cancelled (stays true between two processes).
    pub(crate) fn is_cancelled(&self, key: &str) -> bool {
        self.cancelled_jobs.lock().unwrap().contains(key)
    }

    /// The task ended: forget its cancel, stop and restart marks.
    pub(crate) fn finish(&self, key: &str) {
        self.cancelled_jobs.lock().unwrap().remove(key);
        self.stopped.lock().unwrap().remove(key);
        self.restarting.lock().unwrap().remove(key);
    }

    pub(crate) fn remove(&self, key: &str) {
        self.pids.lock().unwrap().remove(key);
        self.cancelled.lock().unwrap().remove(key);
    }

    /// Cancel: signal the watching thread and stop the process.
    pub fn cancel(&self, key: &str) {
        self.cancelled_jobs.lock().unwrap().insert(key.into());
        if let Some(flag) = self.cancelled.lock().unwrap().get(key) {
            flag.store(true, Ordering::SeqCst);
        }
        if let Some(pid) = self.pids.lock().unwrap().get(key) {
            tools::kill_tree(*pid);
        }
    }

    /// Stop a live recording and save it. On Mac and Linux yt-dlp gets SIGINT and finishes the
    /// recording properly itself (it sends "q" to ffmpeg). Windows has no such signal: the process
    /// is stopped and run_job saves the partial recording.
    pub fn stop(&self, key: &str) {
        self.stopped.lock().unwrap().insert(key.into());
        let Some(pid) = self.pids.lock().unwrap().get(key).copied() else { return };
        #[cfg(unix)]
        // SAFETY: kill only sends a signal (to the yt-dlp process only, not the group)
        unsafe {
            libc::kill(pid as i32, libc::SIGINT);
        }
        #[cfg(windows)]
        tools::kill_tree(pid);
    }

    fn take_stopped(&self, key: &str) -> bool {
        self.stopped.lock().unwrap().remove(key)
    }

    /// Set the shared speed limit. yt-dlp gets the limit at start, so the given running downloads
    /// restart (they continue the partial file, not from scratch).
    pub fn set_limit(&self, bytes_per_sec: Option<u64>, share: usize, restart: &[String]) {
        self.limit.store(bytes_per_sec.unwrap_or(0), Ordering::SeqCst);
        self.share.store(share.max(1), Ordering::SeqCst);
        let pids = self.pids.lock().unwrap();
        for id in restart {
            if let Some(pid) = pids.get(id) {
                self.restarting.lock().unwrap().insert(id.clone());
                tools::kill_tree(*pid);
            }
        }
    }

    /// The limit of one download (bytes/s), or None.
    fn job_rate(&self) -> Option<u64> {
        let limit = self.limit.load(Ordering::SeqCst);
        (limit > 0).then(|| (limit / self.share.load(Ordering::SeqCst).max(1) as u64).max(10_000))
    }

    fn take_restarting(&self, key: &str) -> bool {
        self.restarting.lock().unwrap().remove(key)
    }

    /// On quit every running process stops.
    pub fn kill_all(&self) {
        for pid in self.pids.lock().unwrap().values() {
            tools::kill_tree(*pid);
        }
    }
}

fn ytdlp_path() -> Result<PathBuf, String> {
    tools::find_ytdlp().ok_or_else(|| "yt-dlp not found".to_string())
}

fn ytdlp_command(ytdlp: &Path) -> std::process::Command {
    let mut cmd = quiet_command(&ytdlp.to_string_lossy());
    // the yt-dlp program is Python too: ask for UTF-8 output (otherwise on Windows the console code
    // page would break accented titles)
    cmd.env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1");
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    tools::own_group(&mut cmd);
    cmd
}

/// Collect stderr on a separate thread (otherwise a full pipe could block the process).
fn collect_stderr(child: &mut Child) -> std::thread::JoinHandle<String> {
    let mut err = child.stderr.take().unwrap();
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = err.read_to_end(&mut buf);
        String::from_utf8_lossy(&buf).into_owned()
    })
}

/// yt-dlp's error message: the ERROR lines if any, otherwise the last lines.
fn error_text(stderr: &str) -> String {
    let errors: Vec<&str> = stderr.lines().filter(|l| l.starts_with("ERROR")).collect();
    if !errors.is_empty() {
        return errors.join("\n");
    }
    let lines: Vec<&str> = stderr.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(3)..].join("\n")
}

// ---------- fetching info ----------

/// What the UI gets about the fetched video (the full -J output can be hundreds of kB).
#[derive(Serialize)]
pub struct VideoInfo {
    kind: &'static str, // "video" or "playlist"
    url: String,
    id: String,
    title: String,
    uploader: String,
    extractor: String,
    is_youtube: bool,
    webpage_url: String,
    thumbnail: String,
    duration: Option<f64>,
    upload_date: String,
    live_status: String,
    heights: Vec<i64>,
    has_video: bool,
    /// estimated size per resolution: (bytes, exact)
    sizes: HashMap<i64, (f64, bool)>,
    /// resolutions also available in HDR, and the estimated size of the HDR variant
    hdr_heights: Vec<i64>,
    hdr_sizes: HashMap<i64, (f64, bool)>,
    /// the selectable subtitles
    subs: Vec<media::SubChoice>,
    /// the file name in the chosen style, without resolution (the UI adds it: _1080p)
    basename: String,
    /// when downloading a direct video link found in the page (the page is the Referer)
    media_url: Option<String>,
    /// videos of a playlist or channel (at most 100)
    entries: Vec<media::PlaylistEntry>,
    capped: bool,
    /// live stream: is it live now, and when did it start (unix time)
    is_live: bool,
    started: Option<f64>,
}

fn summarize(url: &str, info: &Value, name_style: &str) -> VideoInfo {
    let is_playlist = media::s(info, "_type") == "playlist"
        || (info.get("entries").is_some_and(|e| !e.is_null()) && info.get("formats").is_none());
    let (heights, has_video) = media::video_heights(info);
    let sizes = heights
        .iter()
        .filter_map(|h| media::estimate_size(info, *h, false).map(|e| (*h, e)))
        .collect();
    let hdr_heights = media::hdr_heights(info);
    let hdr_sizes = hdr_heights
        .iter()
        .filter_map(|h| media::estimate_size(info, *h, true).map(|e| (*h, e)))
        .collect();
    let first = |keys: &[&str]| keys.iter().map(|k| media::s(info, k)).find(|v| !v.is_empty()).unwrap_or("").to_string();
    let extractor = first(&["extractor_key", "extractor"]);
    let id = media::s(info, "id").to_string();
    VideoInfo {
        kind: if is_playlist { "playlist" } else { "video" },
        url: url.into(),
        is_youtube: extractor.to_lowercase().starts_with("youtube") && !id.is_empty(),
        id,
        title: media::s(info, "title").into(),
        uploader: first(&["uploader", "channel"]),
        extractor,
        webpage_url: media::s(info, "webpage_url").into(),
        thumbnail: media::s(info, "thumbnail").into(),
        duration: media::num(info, "duration"),
        upload_date: media::s(info, "upload_date").into(),
        live_status: media::s(info, "live_status").into(),
        heights,
        has_video,
        sizes,
        hdr_heights,
        hdr_sizes,
        subs: media::subtitle_choices(info),
        basename: media::build_basename(info, None, false, name_style),
        media_url: info.get("_vr_media_url").and_then(Value::as_str).map(String::from),
        entries: Vec::new(),
        capped: false,
        is_live: info.get("is_live").and_then(Value::as_bool).unwrap_or(false) || media::s(info, "live_status") == "is_live",
        started: media::num(info, "release_timestamp").or_else(|| media::num(info, "timestamp")),
    }
}

/// One `yt-dlp -J` run: returns the JSON. Message lines go to `on_message`. On cancel
/// `Err("cancelled")`.
fn run_json(
    running: &Running,
    key: &str,
    url: &str,
    cookie_browser: &str,
    extra: &[&str],
    on_message: Option<&Channel<String>>,
) -> Result<Value, String> {
    let ytdlp = ytdlp_path()?;
    let mut cmd = ytdlp_command(&ytdlp);
    cmd.args(tools::ytdlp_base_args(&ytdlp, cookie_browser))
        .args(["-J", "--no-quiet", "--no-warnings", "--no-playlist"])
        .args(extra)
        .args(["--", url]);
    let mut child = cmd.spawn().map_err(|e| format!("yt-dlp: {e}"))?;
    let cancelled = running.add(key, child.id());
    let stderr = collect_stderr(&mut child);
    // because of --no-quiet the messages come before the JSON on the same output; the JSON is the
    // last line starting with "{"
    let mut json_line = String::new();
    for line in crate::system::lossy_lines(child.stdout.take().unwrap()) {
        if line.starts_with('{') {
            json_line = line;
        } else if let Some(ch) = on_message {
            let _ = ch.send(line);
        }
    }
    let status = child.wait();
    let err = stderr.join().unwrap_or_default();
    running.remove(key);
    if cancelled.load(Ordering::SeqCst) {
        return Err("cancelled".into());
    }
    if json_line.is_empty() || !status.map(|s| s.success()).unwrap_or(false) {
        return Err(error_text(&err));
    }
    serde_json::from_str(&json_line).map_err(|e| e.to_string())
}

/// Is it a playlist or channel.
fn is_playlist(info: &Value) -> bool {
    media::s(info, "_type") == "playlist"
        || (info.get("entries").is_some_and(|e| !e.is_null()) && info.get("formats").is_none())
}

/// Fetch the video info. `on_message` gets every yt-dlp message line (the UI estimates progress
/// from them); the "\u{1}sniff" line means we are searching the page for the video.
pub fn fetch(
    running: &Running,
    fetch_id: &str,
    url: &str,
    cookie_browser: &str,
    name_style: &str,
    on_message: &Channel<String>,
) -> Result<VideoInfo, String> {
    // at the end of the task its remembered cancel is cleared (Drop: on any return from the
    // function)
    let _done = Finish(running, fetch_id);
    let flat = ["--flat-playlist", "--playlist-end", "100"];
    let first = run_json(running, fetch_id, url, cookie_browser, &flat, Some(on_message));
    if first.as_ref().err().is_some_and(|e| e == "cancelled") {
        return Err("cancelled".into());
    }
    if let Ok(info) = &first {
        if is_playlist(info) {
            let mut info = info.clone();
            let mut entries = media::collect_playlist_entries(&info, PLAYLIST_MAX as usize);
            if entries.is_empty() {
                // channel home page: look at the Videos tab
                if let Some(tab) = media::find_videos_tab(&info) {
                    info = run_json(running, fetch_id, &tab, cookie_browser, &flat, Some(on_message))?;
                    entries = media::collect_playlist_entries(&info, PLAYLIST_MAX as usize);
                }
            }
            let mut v = summarize(url, &info, name_style);
            v.kind = "playlist";
            v.capped = entries.len() >= PLAYLIST_MAX as usize;
            v.entries = entries;
            return Ok(v);
        }
        if !media::video_heights(info).0.is_empty() {
            return Ok(summarize(url, info, name_style));
        }
    }
    // yt-dlp found no proper video: look at the page source
    let _ = on_message.send("\u{1}sniff".into());
    let orig = first.as_ref().ok();
    if let Some(better) = sniff_best(running, fetch_id, url, cookie_browser, orig)? {
        return Ok(summarize(url, &better, name_style));
    }
    match first {
        Ok(info) => Ok(summarize(url, &info, name_style)),
        Err(e) => Err(e),
    }
}

/// Text of a page (for media sniffing), at most 3 MB.
fn fetch_page(url: &str, referer: Option<&str>) -> Option<String> {
    let mut req = ureq::get(url).header(
        "User-Agent",
        "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15",
    );
    if let Some(r) = referer {
        req = req.header("Referer", r);
    }
    let mut resp = req.call().ok()?;
    let data = resp.body_mut().with_config().limit(3_000_000).read_to_vec().ok()?;
    Some(String::from_utf8_lossy(&data).into_owned())
}

/// Fallback title if neither the page nor the video has one: the last meaningful part of the URL.
fn page_title_from_url(url: &str) -> String {
    let no_query = url.split(['?', '#']).next().unwrap_or(url);
    let after_scheme = no_query.split("://").nth(1).unwrap_or(no_query);
    let (host, path) = after_scheme.split_once('/').unwrap_or((after_scheme, ""));
    let path = path.trim_end_matches('/');
    let mut name = path.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(host).to_string();
    for ext in [".html", ".htm", ".php", ".aspx", ".asp"] {
        if let Some(stripped) = name.strip_suffix(ext) {
            name = stripped.to_string();
            break;
        }
    }
    name.chars().take(80).collect()
}

/// If yt-dlp does not know the site, look for the real video link in the page. Returns the best
/// match (highest resolution, longest), or None.
fn sniff_best(
    running: &Running,
    fetch_id: &str,
    page_url: &str,
    cookie_browser: &str,
    orig: Option<&Value>,
) -> Result<Option<Value>, String> {
    let candidates: Vec<String> = media::sniff_media_urls(fetch_page, page_url, 6).into_iter().take(5).collect();
    let score = |i: &Value| {
        let (h, has) = media::video_heights(i);
        (h.first().copied().unwrap_or(0), i64::from(has), (media::num(i, "duration").unwrap_or(0.0) * 1000.0) as i64)
    };
    let mut best: Option<(String, Value)> = None;
    let mut best_score = orig.map(score).unwrap_or((-1, -1, -1));
    for cand in candidates {
        let referer = format!("Referer:{page_url}");
        match run_json(running, fetch_id, &cand, cookie_browser, &["--add-headers", &referer], None) {
            Err(e) if e == "cancelled" => return Err(e),
            Err(_) => continue,
            Ok(info) => {
                if is_playlist(&info) || !media::video_heights(&info).1 {
                    continue;
                }
                let sc = score(&info);
                if sc > best_score {
                    best_score = sc;
                    best = Some((cand, info));
                }
            }
        }
    }
    let Some((cand, mut info)) = best else { return Ok(None) };
    if let Some(o) = orig {
        for key in ["title", "uploader", "upload_date", "thumbnail", "duration"] {
            let has_orig = o.get(key).is_some_and(|v| !v.is_null() && v != "" && v != 0);
            if has_orig && (key != "duration" || media::num(&info, key).is_none()) {
                info[key] = o[key].clone();
            }
        }
    }
    let title = media::s(&info, "title").to_lowercase();
    if title.is_empty() || title.ends_with(".m3u8") || title.ends_with(".mp4") {
        info["title"] = Value::String(page_title_from_url(page_url));
    }
    info["_vr_media_url"] = Value::String(cand);
    Ok(Some(info))
}

// ---------- temporary folders ----------

/// Parent of the downloads' temp folders. If the given folder cannot be used (e.g. the external
/// disk is missing), the default one.
fn temp_parent(base: Option<&str>) -> PathBuf {
    if let Some(base) = base {
        let p = Path::new(base);
        let writable = fs_writable(p);
        if p.is_dir() && writable {
            return p.join(TEMP_DIR_NAME);
        }
        log_error("temp_parent", &format!("nem használható mappa, alapértelmezett lesz ({base})"));
    }
    std::env::temp_dir().join(TEMP_DIR_NAME)
}

fn fs_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".vr-write-test-{}", std::process::id()));
    let ok = std::fs::write(&probe, b"").is_ok();
    let _ = std::fs::remove_file(&probe);
    ok
}

/// A new empty temp folder for a download (job_...).
fn make_job_temp(base: Option<&str>, job_id: &str) -> std::io::Result<PathBuf> {
    let parent = temp_parent(base);
    std::fs::create_dir_all(&parent)?;
    let stamp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
    let dir = parent.join(format!("job_{}_{}_{}", std::process::id(), job_id, stamp.as_millis()));
    std::fs::create_dir(&dir)?;
    Ok(dir)
}

/// At startup delete temp folders of unfinished downloads older than 1 day. Only touches our own
/// "job_" folders.
pub fn cleanup_old_temp(base: Option<&str>) {
    let limit = SystemTime::now() - Duration::from_secs(24 * 3600);
    let mut roots = vec![std::env::temp_dir()];
    if let Some(b) = base {
        roots.push(PathBuf::from(b));
    }
    for root in roots {
        let Ok(entries) = std::fs::read_dir(root.join(TEMP_DIR_NAME)) else { continue };
        for e in entries.flatten() {
            let old = e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t < limit);
            if e.file_name().to_string_lossy().starts_with("job_") && e.path().is_dir() && old {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
}

// ---------- downloading ----------

/// A download, as the UI sends it.
#[derive(serde::Deserialize, Clone, Default)]
pub struct JobSpec {
    pub id: String,
    pub url: String,
    pub folder: String,
    pub basename: String,
    pub audio: bool,
    pub kbps: u32,
    pub height: Option<i64>,
    pub cookie_browser: String,
    pub temp_local: bool,
    pub temp_dir: Option<String>,
    #[serde(default)]
    pub hdr: bool,
    /// only the selected part: (start, end) in seconds
    #[serde(default)]
    pub clip: Option<(f64, f64)>,
    /// key of the subtitle to download ("en" or "auto:en-orig")
    #[serde(default)]
    pub sub: Option<String>,
    /// for playlists: the wanted subtitle language ("orig", "hu", "en"), decided at start
    #[serde(default)]
    pub sub_pref: Option<String>,
    /// playlist video: its info is only fetched when it starts
    #[serde(default)]
    pub lazy: bool,
    /// for a video link found in a page: the page URL
    #[serde(default)]
    pub referer: Option<String>,
    #[serde(default)]
    pub name_style: String,
    /// SponsorBlock: (mode, categories) if requested; mode: "remove", "fade", "mark"
    #[serde(default)]
    pub sponsorblock: Option<(String, Vec<String>)>,
    /// cover, title, artist, chapters into the file
    #[serde(default)]
    pub embed_meta: bool,
    /// settings of the cut with fades (seconds and the card text)
    #[serde(default)]
    pub sb_fade_before: Option<f64>,
    #[serde(default)]
    pub sb_card: Option<f64>,
    #[serde(default)]
    pub sb_fade_after: Option<f64>,
    #[serde(default)]
    pub sb_text: Option<String>,
    /// recording a live stream
    #[serde(default)]
    pub live: bool,
    /// from the start of the stream (YouTube only)
    #[serde(default)]
    pub live_from_start: bool,
}

impl JobSpec {
    pub fn ext(&self) -> &'static str {
        if self.audio {
            ".mp3"
        } else if self.hdr {
            ".mkv"
        } else {
            ".mp4"
        }
    }
}

#[derive(Serialize, Clone)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum JobEvent {
    Progress { pct: Option<f64>, speed: Option<f64>, eta: Option<f64> },
    /// selected part: from ffmpeg's -progress file (done: finished part in seconds)
    Clip { done: Option<f64>, total: f64, secs: u64 },
    /// playlist video: the exact info arrived at start
    Resolved {
        basename: String,
        title: String,
        uploader: String,
        upload_date: String,
        duration: Option<f64>,
        thumbnail: String,
        sub: Option<String>,
    },
    /// post-processing (merging, mp3 conversion): cannot be cancelled now
    Processing { what: String },
    /// making the SponsorBlock fades (can be cancelled)
    Fade { pct: f64 },
    /// every second while recording live: elapsed time and size of the files
    Live { secs: u64, size: u64 },
    Done {
        path: String,
        size: Option<u64>,
        sub_failed: bool,
        /// if the fades failed and a plain cut was made
        fade_failed: bool,
        /// if the cover could not be embedded
        thumb_failed: bool,
    },
    Error { message: String },
    Cancelled { removed: usize },
}

const CLIP_VIDEO_BITRATE: [(i64, &str); 5] = [(2160, "35M"), (1440, "18M"), (1080, "10M"), (720, "6M"), (0, "4M")];

/// ffmpeg's encoders (asked once).
pub(crate) fn ffmpeg_encoders() -> &'static str {
    static CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        tools::find("ffmpeg")
            .and_then(|f| {
                quiet_command(&f.to_string_lossy())
                    .args(["-hide_banner", "-encoders"])
                    .stdin(Stdio::null())
                    .stderr(Stdio::null())
                    .output()
                    .ok()
            })
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    })
}

/// ffmpeg output options for downloading the selected part, progress goes to a file. None if there
/// is no fast encoder: then a keyframe-accurate cut without re-encoding.
fn clip_encode_args(height: Option<i64>, progress_file: &str) -> Option<Vec<String>> {
    let encs = ffmpeg_encoders();
    let mut a: Vec<String> = if cfg!(target_os = "macos") && encs.contains("h264_videotoolbox") {
        let h = height.unwrap_or(1080);
        let rate = CLIP_VIDEO_BITRATE.iter().find(|(min, _)| h >= *min).map_or("4M", |(_, r)| r);
        vec!["-c:v".into(), "h264_videotoolbox".into(), "-b:v".into(), rate.into(), "-allow_sw".into(), "1".into()]
    } else if encs.contains("libx264") {
        ["-c:v", "libx264", "-preset", "veryfast", "-crf", "18"].map(String::from).to_vec()
    } else {
        return None;
    };
    a.extend(["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k", "-progress"].map(String::from));
    a.push(progress_file.into());
    Some(a)
}

/// Quote an option for yt-dlp's --downloader-args (shlex rules).
fn sh_quote(arg: &str) -> String {
    if !arg.is_empty() && arg.chars().all(|c| c.is_ascii_alphanumeric() || "-_.:/=+,%@".contains(c)) {
        return arg.to_string();
    }
    format!("'{}'", arg.replace('\'', "'\"'\"'"))
}

/// Length of the part finished so far, in seconds, from ffmpeg's -progress file.
fn read_ffmpeg_progress(path: &Path) -> Option<f64> {
    let data = std::fs::read(path).ok()?;
    let tail = String::from_utf8_lossy(&data[data.len().saturating_sub(2048)..]).into_owned();
    tail.lines().rev().find_map(|l| l.strip_prefix("out_time_us=")).and_then(|v| v.trim().parse::<i64>().ok()).map(|us| (us as f64 / 1e6).max(0.0))
}

/// Format for online playback (the player plays anything, so no mp4 needed): the chosen resolution,
/// SDR unless HDR is requested.
pub fn stream_format(height: Option<i64>, audio: bool, hdr: bool) -> String {
    if audio {
        return "ba/b".into();
    }
    if hdr {
        return media::hdr_format_selector(height);
    }
    let lim = height.map(|h| format!("[height<=?{h}]")).unwrap_or_default();
    format!("bv*{lim}[dynamic_range=SDR]+ba/bv*{lim}+ba/b{lim}/b")
}

/// yt-dlp format selector, post-processing, subtitles and selected part.
fn job_args(job: &JobSpec, with_sub: bool, progress_file: &Path) -> Vec<String> {
    let mut a: Vec<String> = Vec::new();
    if job.audio {
        a.extend(["-f", "bestaudio/best", "-x", "--audio-format", "mp3"].map(String::from));
        a.push("--audio-quality".into());
        a.push(format!("{}K", job.kbps));
    } else if job.hdr {
        // HDR video is VP9.2/AV1, which many players do not play in mp4: mkv is the container
        a.extend(["-f".into(), media::hdr_format_selector(job.height)]);
        a.extend(["--merge-output-format", "mkv"].map(String::from));
    } else {
        let sel = match job.height {
            Some(h) => format!("bv*[height<=?{h}][ext=mp4]+ba[ext=m4a]/bv*[height<=?{h}]+ba/b[height<=?{h}]/b"),
            None => "bv*+ba/b".into(), // unknown resolution: ask for the best
        };
        a.extend(["-f".into(), sel]);
        a.extend(["--merge-output-format", "mp4", "--remux-video", "mp4"].map(String::from));
    }
    if let Some((start, end)) = job.clip {
        // only the selected part: a new keyframe is placed at the exact cut point
        a.push("--download-sections".into());
        a.push(format!("*{start}-{end}"));
        // yt-dlp splits it with shlex: forward slashes on Windows too (backslashes would be lost)
        let pf = progress_file.to_string_lossy().replace('\\', "/");
        let enc = if job.hdr {
            None
        } else if job.audio {
            Some(vec!["-progress".to_string(), pf.clone()])
        } else {
            clip_encode_args(job.height, &pf)
        };
        let ffmpeg_o = match enc {
            Some(enc) => {
                a.push("--force-keyframes-at-cuts".into());
                enc
            }
            // HDR or no fast encoder: no re-encoding, cut at the nearest keyframe
            None => vec!["-progress".to_string(), pf],
        };
        a.push("--downloader-args".into());
        a.push(format!("ffmpeg_o:{}", ffmpeg_o.iter().map(|x| sh_quote(x)).collect::<Vec<_>>().join(" ")));
    }
    if let (Some(sub), true) = (&job.sub, with_sub) {
        // the subtitle is a separate .srt next to the video with the same name: players load it
        // automatically
        let (flag, lang) = match sub.strip_prefix("auto:") {
            Some(l) => ("--write-auto-subs", l),
            None => ("--write-subs", sub.as_str()),
        };
        a.extend([flag, "--sub-langs", lang, "--sub-format", "srt/vtt/best", "--convert-subs", "srt"].map(String::from));
    }
    if job.live && job.live_from_start {
        a.push("--live-from-start".into());
    }
    if let Some(r) = &job.referer {
        a.push("--add-headers".into());
        a.push(format!("Referer:{r}"));
    }
    // SponsorBlock: yt-dlp does the plain cut and the marking; the cut with fades runs after the
    // download with our own processing (always a plain cut for HDR)
    let sb = job.sponsorblock.as_ref().filter(|(_, cats)| !cats.is_empty());
    if let Some((mode, cats)) = sb {
        let cats = cats.join(",");
        match (mode.as_str(), job.hdr) {
            ("mark", _) => a.extend(["--sponsorblock-mark".into(), cats]),
            ("fade", false) => {}
            _ => a.extend(["--sponsorblock-remove".into(), cats]),
        }
        a.extend(["--sponsorblock-chapter-title".into(), "[SponsorBlock]: %(category_names)l".into()]);
    }
    if job.embed_meta {
        a.extend(["--embed-metadata", "--embed-chapters"].map(String::from));
        if !job.live {
            a.push("--embed-thumbnail".into());
        }
    } else if sb.is_some() {
        a.push("--embed-chapters".into());
    }
    a
}

fn wants_fade(job: &JobSpec) -> bool {
    !job.hdr && job.sponsorblock.as_ref().is_some_and(|(m, cats)| m == "fade" && !cats.is_empty())
}

/// The progress line: "VRP status downloaded total estimate speed eta fragment fragment_count".
fn progress_template() -> String {
    let fields = [
        "status", "downloaded_bytes", "total_bytes", "total_bytes_estimate", "speed", "eta",
        "fragment_index", "fragment_count",
    ];
    let parts: Vec<String> = fields.iter().map(|f| format!("%(progress.{f})s")).collect();
    format!("download:{PROGRESS_PREFIX}{}", parts.join(" "))
}

/// A progress line: (status, percent, speed bytes/s, seconds left).
type Progress = (String, Option<f64>, Option<f64>, Option<f64>);

fn parse_progress(line: &str) -> Option<Progress> {
    let rest = line.strip_prefix(PROGRESS_PREFIX)?;
    let p: Vec<&str> = rest.split(' ').collect();
    if p.len() < 8 {
        return None;
    }
    let n = |i: usize| p[i].parse::<f64>().ok().filter(|v| v.is_finite());
    let total = n(2).filter(|v| *v > 0.0).or(n(3).filter(|v| *v > 0.0));
    let pct = match (n(1), total, n(6), n(7)) {
        (Some(done), Some(total), _, _) => Some(done / total * 100.0),
        (_, None, Some(i), Some(c)) if c > 0.0 => Some(i / c * 100.0),
        _ => None,
    };
    Some((p[0].to_string(), pct.map(|v| v.min(100.0)), n(4), n(5)))
}

/// What is happening in post-processing (yt-dlp's [Merger], [ExtractAudio] ... lines).
fn processing_step(line: &str, audio: bool) -> Option<&'static str> {
    if line.starts_with("[Merger]") || line.starts_with("[VideoRemuxer]") {
        Some("merge")
    } else if line.starts_with("[ExtractAudio]") {
        Some("mp3")
    } else if line.starts_with("[FixupM3u8]") || line.starts_with("[FixupM4a]") {
        Some(if audio { "mp3" } else { "merge" })
    } else {
        None
    }
}

/// Playlist video: fetch the exact title, date and thumbnail at start. `make_unique` keeps the file
/// name collision-free.
fn resolve_lazy(running: &Running, job: &mut JobSpec, make_unique: &dyn Fn(&str) -> String) -> Result<JobEvent, String> {
    let info = run_json(running, &job.id, &job.url, &job.cookie_browser, &[], None)?;
    let base = media::build_basename(&info, job.height, job.hdr, &job.name_style);
    job.basename = make_unique(&base);
    if !job.audio
        && let Some(pref) = &job.sub_pref {
            job.sub = media::pick_subtitle(&info, pref);
        }
    let first = |keys: &[&str]| keys.iter().map(|k| media::s(&info, k)).find(|v| !v.is_empty()).unwrap_or("").to_string();
    job.lazy = false;
    Ok(JobEvent::Resolved {
        basename: job.basename.clone(),
        title: media::s(&info, "title").into(),
        uploader: first(&["uploader", "channel"]),
        upload_date: media::s(&info, "upload_date").into(),
        duration: job.clip.map(|(a, b)| b - a).or_else(|| media::num(&info, "duration")),
        thumbnail: media::s(&info, "thumbnail").into(),
        sub: job.sub.clone(),
    })
}

/// Result of one yt-dlp run.
struct Attempt {
    ok: bool,
    error: String,
    final_path: Option<String>,
    video_id: Option<String>,
    cancelled: bool,
    /// live recording: the user stopped it (with saving)
    stopped: bool,
    /// must restart because the speed limit changed
    restarted: bool,
}

/// The event sender: can be shared between threads (Arc is a shared-ownership pointer).
type Sender = Arc<dyn Fn(JobEvent) + Send + Sync>;

fn attempt(running: &Running, job: &JobSpec, tmp_dir: Option<&Path>, with_sub: bool, progress_file: &Path, send: &Sender) -> Attempt {
    let ytdlp = match ytdlp_path() {
        Ok(p) => p,
        Err(e) => return Attempt { ok: false, error: e, final_path: None, video_id: None, cancelled: false, stopped: false, restarted: false },
    };
    // the % sign must be doubled, otherwise yt-dlp would read it as a template
    let name_tmpl = format!("{}.%(ext)s", job.basename.replace('%', "%%"));
    let mut cmd = ytdlp_command(&ytdlp);
    cmd.args(tools::ytdlp_base_args(&ytdlp, &job.cookie_browser))
        .args(["--no-playlist", "--newline", "--no-quiet", "--no-warnings"])
        // -v: on error yt-dlp also prints the exact place (traceback), which goes to the log
        .arg("-v")
        .args(["--progress-template", &progress_template()])
        .args(["--print", &format!("after_move:{FILE_PREFIX}%(filepath)s"), "--no-simulate"])
        .args(["--print", &format!("after_move:{ID_PREFIX}%(id)s")])
        .args(job_args(job, with_sub, progress_file))
        .args(["-o", &name_tmpl]);
    // share of the common speed limit (not for selected parts and live streams: ffmpeg downloads
    // those)
    if let Some(rate) = running.job_rate().filter(|_| job.clip.is_none() && !job.live) {
        cmd.args(["--limit-rate", &rate.to_string()]);
    }
    match tmp_dir {
        Some(tmp) => {
            cmd.args(["-P", &format!("home:{}", job.folder)]);
            cmd.args(["-P", &format!("temp:{}", tmp.to_string_lossy())]);
        }
        None => {
            cmd.args(["-P", &job.folder]);
        }
    }
    cmd.args(["--", &job.url]);
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Attempt { ok: false, error: format!("yt-dlp: {e}"), final_path: None, video_id: None, cancelled: false, stopped: false, restarted: false },
    };
    let cancelled = running.add(&job.id, child.id());
    let stderr = collect_stderr(&mut child);
    // for a selected part yt-dlp sends no progress: read ffmpeg's -progress file every second
    let ticking = Arc::new(AtomicBool::new(job.clip.is_some()));
    if let Some((start, end)) = job.clip {
        let ticking = ticking.clone();
        let pf = progress_file.to_path_buf();
        let events = send.clone();
        let t0 = Instant::now();
        std::thread::spawn(move || {
            let total = (end - start).max(0.1);
            while ticking.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_secs(1));
                if !ticking.load(Ordering::SeqCst) {
                    break;
                }
                events(JobEvent::Clip { done: read_ffmpeg_progress(&pf), total, secs: t0.elapsed().as_secs() });
            }
        });
    }
    // live recording: elapsed time and size of the files every second
    let live_ticking = Arc::new(AtomicBool::new(job.live));
    if job.live {
        let ticking = live_ticking.clone();
        let events = send.clone();
        let dir = tmp_dir.map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from(&job.folder));
        let base = job.basename.clone();
        let t0 = Instant::now();
        std::thread::spawn(move || {
            while ticking.load(Ordering::SeqCst) {
                std::thread::sleep(Duration::from_secs(1));
                if !ticking.load(Ordering::SeqCst) {
                    break;
                }
                let size: u64 = std::fs::read_dir(&dir)
                    .into_iter()
                    .flatten()
                    .flatten()
                    .filter(|e| e.file_name().to_string_lossy().starts_with(&base))
                    .filter_map(|e| e.metadata().ok().map(|m| m.len()))
                    .sum();
                events(JobEvent::Live { secs: t0.elapsed().as_secs(), size });
            }
        });
    }
    let mut last_post = Instant::now() - Duration::from_secs(1);
    let mut final_path: Option<String> = None;
    let mut video_id: Option<String> = None;
    // the last (non-progress) output lines: logged on error
    let mut recent: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    for line in crate::system::lossy_lines(child.stdout.take().unwrap()) {
        if !line.starts_with(PROGRESS_PREFIX) {
            if recent.len() == 15 {
                recent.pop_front();
            }
            recent.push_back(line.clone());
        }
        if let Some((status, pct, speed, eta)) = parse_progress(&line) {
            if status == "downloading" && !job.live {
                // at most ~4 updates per second
                if last_post.elapsed() >= Duration::from_millis(250) || pct.unwrap_or(0.0) >= 100.0 {
                    last_post = Instant::now();
                    send(JobEvent::Progress { pct, speed, eta });
                }
            }
        } else if let Some(path) = line.strip_prefix(FILE_PREFIX) {
            final_path = Some(path.trim().to_string());
        } else if let Some(id) = line.strip_prefix(ID_PREFIX) {
            video_id = Some(id.trim().to_string());
        } else if let Some(step) = processing_step(&line, job.audio) {
            ticking.store(false, Ordering::SeqCst);
            live_ticking.store(false, Ordering::SeqCst);
            send(JobEvent::Processing { what: step.into() });
        }
    }
    let status = child.wait();
    ticking.store(false, Ordering::SeqCst);
    live_ticking.store(false, Ordering::SeqCst);
    let err = stderr.join().unwrap_or_default();
    let stopped = running.take_stopped(&job.id);
    let restarted = running.take_restarting(&job.id);
    running.remove(&job.id);
    let ok = status.map(|s| s.success()).unwrap_or(false);
    let was_cancelled = cancelled.load(Ordering::SeqCst);
    if !ok && !was_cancelled && !stopped && !restarted {
        log_error("download (yt-dlp kimenet)", &failure_details(&recent, &err));
    }
    Attempt {
        ok,
        error: error_text(&err),
        final_path,
        video_id,
        cancelled: was_cancelled,
        stopped,
        restarted,
    }
}

/// For the log: the last output lines (which step it was at) and the end of stderr (with the
/// traceback, because of -v). Only the relevant [debug] lines are kept.
fn failure_details(recent: &std::collections::VecDeque<String>, stderr: &str) -> String {
    let keep = |l: &&str| {
        !l.trim().is_empty()
            && (!l.starts_with("[debug] ") || l.contains("ffmpeg command line") || l.contains("exe versions"))
    };
    let err: Vec<&str> = stderr.lines().filter(keep).collect();
    let err_tail = &err[err.len().saturating_sub(40)..];
    let out: Vec<&str> = recent.iter().map(String::as_str).collect();
    format!("\n--- kimenet (vége)\n{}\n--- hibakimenet (vége)\n{}", out.join("\n"), err_tail.join("\n"))
}

/// At the end of the task Running forgets its marks (Drop also runs if the function returns early
/// with an error).
struct Finish<'a>(&'a Running, &'a str);

impl Drop for Finish<'_> {
    fn drop(&mut self) {
        self.0.finish(self.1);
    }
}

/// The full run of a download (call it on a separate thread). Events go to the channel.
pub fn run_job(running: &Running, mut job: JobSpec, events: Channel<JobEvent>, make_unique: &dyn Fn(&str) -> String) {
    let send: Sender = Arc::new(move |e: JobEvent| {
        let _ = events.send(e);
    });
    let id = job.id.clone();
    let _done = Finish(running, &id);
    let started = SystemTime::now();
    if job.lazy {
        match resolve_lazy(running, &mut job, make_unique) {
            Ok(e) => send(e),
            Err(e) if e == "cancelled" => return send(JobEvent::Cancelled { removed: 0 }),
            Err(e) => {
                log_error("download (adatok)", &e);
                return send(JobEvent::Error { message: e });
            }
        }
    }
    let folder = PathBuf::from(&job.folder);
    // temporary files on the local disk: only the finished video goes to the target folder (e.g. a
    // NAS)
    let tmp_dir = if job.temp_local {
        match make_job_temp(job.temp_dir.as_deref(), &job.id) {
            Ok(d) => Some(d),
            Err(e) => {
                log_error("make_job_temp", &e.to_string());
                None
            }
        }
    } else {
        None
    };
    let progress_file = std::env::temp_dir().join(format!("vr-clip-{}-{}.txt", std::process::id(), job.id));
    let mut sub_failed = false;
    let mut with_sub = true;
    let mut result = loop {
        let mut r = attempt(running, &job, tmp_dir.as_deref(), with_sub, &progress_file, &send);
        r.cancelled |= running.is_cancelled(&job.id);
        // the speed limit changed: run again with the new limit (continues the partial file); if
        // the download finished successfully meanwhile, there is nothing to restart
        if r.restarted && !r.cancelled && !r.ok {
            continue;
        }
        // if only the subtitle failed, the video is still wanted: run again without subtitles
        if with_sub && !r.ok && !r.cancelled && job.sub.is_some() && r.error.to_lowercase().contains("subtitle") {
            sub_failed = true;
            with_sub = false;
            continue;
        }
        break r;
    };
    // live recording stopped but yt-dlp did not finish it (on Windows the process is killed): copy
    // the partial recording (MPEG-TS for live streams, which is intact) into an mp4
    if result.stopped && !result.cancelled {
        let done = result.final_path.as_ref().map(PathBuf::from).filter(|p| p.is_file());
        if done.is_none() {
            let dir = tmp_dir.clone().unwrap_or_else(|| folder.clone());
            if let Some(saved) = salvage_live(&dir, &folder, &job) {
                result.ok = true;
                result.final_path = Some(saved.to_string_lossy().into_owned());
            }
        } else {
            result.ok = true;
        }
    }
    if let Some(tmp) = &tmp_dir {
        let _ = std::fs::remove_dir_all(tmp);
    }
    let _ = std::fs::remove_file(&progress_file);
    if result.cancelled {
        let mut removed = media::delete_partial_files(&folder, &job.basename);
        if job.sub.is_some() {
            removed += media::delete_subtitle_files(&folder, &job.basename);
        }
        removed += delete_new_output(&folder, &job, started);
        return send(JobEvent::Cancelled { removed });
    }
    let path = result
        .final_path
        .clone()
        .map(PathBuf::from)
        .filter(|p| p.is_file())
        .unwrap_or_else(|| media::find_output_file(&folder, &job.basename, job.ext()));
    // if only the cover cannot be embedded (always the case on some sites), the download does not
    // fail
    let thumb_failed = !result.ok && path.is_file() && job.embed_meta && result.error.to_lowercase().contains("thumbnail");
    if result.stopped && path.is_file() {
        result.ok = true;
    }
    if (result.ok || thumb_failed) && path.is_file() {
        // SponsorBlock with fades: our own processing after the download
        let mut fade_failed = false;
        if wants_fade(&job) {
            match sponsor_fade(running, &job, &path, result.video_id.as_deref(), &send) {
                Ok(()) => {}
                Err(e) if e == "cancelled" => {
                    // delete the file created by this download
                    let mut removed = usize::from(std::fs::remove_file(&path).is_ok());
                    if job.sub.is_some() {
                        removed += media::delete_subtitle_files(&folder, &job.basename);
                    }
                    return send(JobEvent::Cancelled { removed });
                }
                Err(e) => {
                    log_error("SponsorBlock áttűnés", &e);
                    fade_failed = true;
                }
            }
        }
        let size = std::fs::metadata(&path).ok().map(|m| m.len());
        send(JobEvent::Done { path: path.to_string_lossy().into_owned(), size, sub_failed, fade_failed, thumb_failed });
    } else {
        log_error("download", &result.error);
        send(JobEvent::Error { message: result.error });
    }
}

/// SponsorBlock cut with fades (after the download). If the fades fail, a plain cut runs and Err is
/// returned (the caller reports "without fades"). On cancel Err("cancelled").
fn sponsor_fade(running: &Running, job: &JobSpec, path: &Path, video_id: Option<&str>, send: &Sender) -> Result<(), String> {
    let Some((_, cats)) = &job.sponsorblock else { return Ok(()) };
    let Some(id) = video_id.filter(|i| !i.is_empty()) else { return Ok(()) };
    let segments: Vec<(String, f64, f64)> = crate::sponsor::fetch_segments(id).into_iter().filter(|(c, _, _)| cats.contains(c)).collect();
    let duration = crate::sponsor::probe(path).map(|p| p.duration).filter(|d| *d > 0.0);
    let cuts = crate::sponsor::merge_cut_ranges(&segments, duration);
    if cuts.is_empty() {
        return Ok(());
    }
    let defaults = crate::sponsor::FadeSettings::default();
    let fs = crate::sponsor::FadeSettings {
        fade_before: job.sb_fade_before.unwrap_or(defaults.fade_before),
        card: job.sb_card.unwrap_or(defaults.card),
        fade_after: job.sb_fade_after.unwrap_or(defaults.fade_after),
        text: job.sb_text.clone().unwrap_or(defaults.text),
    };
    send(JobEvent::Fade { pct: 0.0 });
    let kbps = job.audio.then_some(job.kbps);
    let progress = |pct: f64| send(JobEvent::Fade { pct });
    match crate::sponsor::fade_cut(path, &cuts, &fs, kbps, running, &job.id, &progress) {
        Ok(()) => Ok(()),
        Err(e) if e == "cancelled" => Err(e),
        Err(e) => {
            send(JobEvent::Processing { what: "cut".into() });
            match crate::sponsor::plain_cut(path, &cuts, running, &job.id) {
                Err(c) if c == "cancelled" => Err(c),
                _ => Err(e),
            }
        }
    }
}

/// Save the partial files of a stopped live recording: the `basename.*.part` files (separate video
/// and audio when recording from the start) are written into one mp4 in the target folder without
/// re-encoding. None if there is nothing usable.
fn salvage_live(dir: &Path, folder: &Path, job: &JobSpec) -> Option<PathBuf> {
    let prefix = format!("{}.", job.basename);
    let files: Vec<(PathBuf, u64)> = std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().into_owned();
            n.starts_with(&prefix) && n.ends_with(".part")
        })
        .map(|e| (e.path(), e.metadata().map(|m| m.len()).unwrap_or(0)))
        .filter(|(_, len)| *len > 0)
        .collect();
    if files.is_empty() {
        return None;
    }
    let out = folder.join(format!("{}{}", job.basename, job.ext()));
    let ffmpeg = tools::find("ffmpeg")?;
    let mut cmd = quiet_command(&ffmpeg.to_string_lossy());
    cmd.args(["-hide_banner", "-nostdin", "-y", "-loglevel", "error"]);
    for (f, _) in &files {
        cmd.arg("-i").arg(f);
    }
    for i in 0..files.len() {
        cmd.args(["-map", &i.to_string()]);
    }
    let ok = cmd
        .args(["-c", "copy", "-shortest"])
        .arg(&out)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success());
    if ok && out.is_file() {
        Some(out)
    } else {
        let _ = std::fs::remove_file(&out);
        None
    }
}

/// On cancel delete the file just made (already in the target folder). Only touches a file created
/// during this download.
fn delete_new_output(folder: &Path, job: &JobSpec, started: SystemTime) -> usize {
    let path = media::find_output_file(folder, &job.basename, job.ext());
    let fresh = std::fs::metadata(&path)
        .and_then(|m| m.modified())
        .is_ok_and(|t| t + Duration::from_secs(2) >= started);
    usize::from(path.is_file() && fresh && std::fs::remove_file(&path).is_ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn haladas_sor() {
        let (st, pct, speed, eta) =
            parse_progress("VRP downloading 50 200 NA 1000.5 3 NA NA").unwrap();
        assert_eq!(st, "downloading");
        assert_eq!(pct, Some(25.0));
        assert_eq!(speed, Some(1000.5));
        assert_eq!(eta, Some(3.0));
        // no size, but fragments (HLS)
        let (_, pct, ..) = parse_progress("VRP downloading 10 NA NA NA NA 5 20").unwrap();
        assert_eq!(pct, Some(25.0));
        assert!(parse_progress("[download] valami").is_none());
    }

    /// Real fetch and download (needs network): cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn valodi_letoltes() {
        // tauri-build copies the bundled yt-dlp and deno into target/debug
        let debug = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().to_path_buf();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs = vec![debug];
        dirs.extend(std::env::split_paths(&path));
        unsafe { std::env::set_var("PATH", std::env::join_paths(dirs).unwrap()) };
        println!("yt-dlp: {:?}, deno: {:?}", tools::find("yt-dlp"), tools::find("deno"));
        let running = Running::default();
        let url = "https://www.youtube.com/watch?v=jNQXAC9IVRw";
        let msgs = Channel::new(|_| Ok(()));
        let info = fetch(&running, "f1", url, "Nincs", "date_title", &msgs).unwrap();
        println!("{} | {} | {:?} | {}", info.title, info.uploader, info.heights, info.basename);
        assert!(!info.heights.is_empty());
        let dir = tempfile::tempdir().unwrap();
        for audio in [false, true] {
            let job = JobSpec {
                id: format!("j{audio}"), url: url.into(), folder: dir.path().to_string_lossy().into(),
                basename: info.basename.clone(), audio, kbps: 192, height: Some(240),
                cookie_browser: "Nincs".into(), temp_local: true, temp_dir: None,
                ..Default::default()
            };
            let seen = Arc::new(Mutex::new(Vec::new()));
            let s2 = seen.clone();
            let events = Channel::new(move |body| {
                if let tauri::ipc::InvokeResponseBody::Json(j) = body { s2.lock().unwrap().push(j) }
                Ok(())
            });
            run_job(&running, job, events, &|b: &str| b.to_string());
            let seen = seen.lock().unwrap();
            println!("{audio}: {} esemény, utolsó: {}", seen.len(), seen.last().unwrap());
            assert!(seen.last().unwrap().contains("\"done\""));
        }
        let names: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        println!("{names:?}");
        assert_eq!(names.len(), 2);
    }

    /// Cancel during a download (needs network): cargo test megszakitas -- --ignored
    #[test]
    #[ignore]
    fn megszakitas() {
        let running = Arc::new(Running::default());
        let dir = tempfile::tempdir().unwrap();
        let job = JobSpec {
            id: "big".into(), url: "https://www.youtube.com/watch?v=aqz-KE-bpKQ".into(),
            folder: dir.path().to_string_lossy().into(), basename: "nagy".into(), audio: false,
            kbps: 192, height: Some(2160), cookie_browser: "Nincs".into(),
            temp_local: false, temp_dir: None,
            ..Default::default()
        };
        let last = Arc::new(Mutex::new(String::new()));
        let l2 = last.clone();
        let events = Channel::new(move |body| {
            if let tauri::ipc::InvokeResponseBody::Json(j) = body { *l2.lock().unwrap() = j }
            Ok(())
        });
        let r2 = running.clone();
        let worker = std::thread::spawn(move || run_job(&r2, job, events, &|b: &str| b.to_string()));
        std::thread::sleep(Duration::from_secs(12));
        println!("megszakítás előtt: {}", last.lock().unwrap());
        running.cancel("big");
        worker.join().unwrap();
        println!("utána: {}", last.lock().unwrap());
        assert!(last.lock().unwrap().contains("cancelled"));
        std::thread::sleep(Duration::from_secs(2));
        let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        println!("maradt: {left:?}");
        assert!(left.is_empty());
        let ps = std::process::Command::new("pgrep").args(["-f", "aqz-KE-bpKQ"]).output().unwrap();
        assert!(ps.stdout.is_empty(), "fut még folyamat");
    }

    /// Selected part, lazy (playlist) download, fetching a list (needs network): cargo test extrak
    /// -- --ignored --nocapture
    #[test]
    #[ignore]
    fn extrak() {
        let debug = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().to_path_buf();
        tools::set_resource_dir(debug);
        let running = Running::default();
        let dir = tempfile::tempdir().unwrap();
        let collect = || {
            let seen = Arc::new(Mutex::new(Vec::<String>::new()));
            let s2 = seen.clone();
            let ch = Channel::new(move |body| {
                if let tauri::ipc::InvokeResponseBody::Json(j) = body { s2.lock().unwrap().push(j) }
                Ok(())
            });
            (seen, ch)
        };
        // selected part (3-8 s) with re-encoding, and a lazy fetch with a subtitle request
        let (seen, ch) = collect();
        let job = JobSpec {
            id: "clip".into(), url: "https://www.youtube.com/watch?v=jNQXAC9IVRw".into(),
            folder: dir.path().to_string_lossy().into(), basename: "ideiglenes".into(),
            kbps: 192, height: Some(240), cookie_browser: "Nincs".into(), temp_local: true,
            clip: Some((3.0, 8.0)), lazy: true, sub_pref: Some("en".into()), name_style: "title".into(),
            ..Default::default()
        };
        run_job(&running, job, ch, &|b: &str| format!("{b}_resz"));
        let ev = seen.lock().unwrap();
        println!("kijelölt rész: {} esemény\n  {}\n  utolsó: {}", ev.len(), ev[0], ev.last().unwrap());
        assert!(ev.last().unwrap().contains("\"done\""));
        assert!(ev.iter().any(|e| e.contains("\"resolved\"")));
        let mp4 = std::fs::read_dir(dir.path()).unwrap().flatten().find(|e| e.file_name().to_string_lossy().ends_with(".mp4")).unwrap();
        let dur = crate::tools::find("ffprobe").map(|f| quiet_command(&f.to_string_lossy())
            .args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"]).arg(mp4.path())
            .output().unwrap().stdout).map(|o| String::from_utf8_lossy(&o).trim().to_string());
        println!("  fájl: {:?}, hossz: {dur:?}", mp4.file_name());
        // fetching a playlist
        let ch: Channel<String> = Channel::new(|_| Ok(()));
        let info = fetch(&running, "pl", "https://www.youtube.com/playlist?list=PLzMcBGfZo4-kCLWnGmK0jUBmGLaJxvi4j", "Nincs", "date_title", &ch).unwrap();
        println!("lista: {} | {} videó, első: {:?}", info.title, info.entries.len(), info.entries.first().map(|e| &e.title));
        assert_eq!(info.kind, "playlist");
    }

    /// Live recording and stop with saving (needs network and a running live stream): cargo test
    /// elo_felvetel -- --ignored --nocapture
    #[test]
    #[ignore]
    fn elo_felvetel() {
        let debug = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().to_path_buf();
        tools::set_resource_dir(debug);
        let from_start = std::env::var("VR_FROM_START").is_ok();
        let only_windows = std::env::var("VR_ONLY_WINDOWS").is_ok();
        for windows_mode in if only_windows { vec![true] } else { vec![false, true] } {
            let running = Arc::new(Running::default());
            let dir = tempfile::tempdir().unwrap();
            let id = format!("live{windows_mode}");
            let job = JobSpec {
                id: id.clone(), url: "https://www.youtube.com/@LofiGirl/live".into(),
                folder: dir.path().to_string_lossy().into(), basename: "elo".into(), kbps: 192,
                height: Some(360), cookie_browser: "Nincs".into(), temp_local: true, live: true,
                live_from_start: from_start, embed_meta: true, ..Default::default()
            };
            let seen = Arc::new(Mutex::new(Vec::<String>::new()));
            let s2 = seen.clone();
            let ch = Channel::new(move |body| {
                if let tauri::ipc::InvokeResponseBody::Json(j) = body { s2.lock().unwrap().push(j) }
                Ok(())
            });
            let r2 = running.clone();
            let worker = std::thread::spawn(move || run_job(&r2, job, ch, &|b: &str| b.to_string()));
            // wait until the recording starts, then 15 s
            for _ in 0..60 {
                std::thread::sleep(Duration::from_secs(1));
                if seen.lock().unwrap().iter().any(|e| e.contains("\"live\"") && !e.contains("\"size\":0")) { break }
            }
            std::thread::sleep(Duration::from_secs(15));
            if windows_mode {
                // Windows has no interrupt signal: kill the process, run_job saves the part
                running.stopped.lock().unwrap().insert(id.clone());
                let pid = *running.pids.lock().unwrap().get(&id).unwrap();
                tools::kill_tree(pid);
            } else {
                running.stop(&id);
            }
            worker.join().unwrap();
            let ev = seen.lock().unwrap();
            let lives: Vec<&String> = ev.iter().filter(|e| e.contains("\"live\"")).collect();
            println!("{}: {} élő esemény, utolsó: {:?}\n  vége: {}", if windows_mode { "Windows-mód" } else { "SIGINT" },
                lives.len(), lives.last(), ev.last().unwrap());
            let mp4 = dir.path().join("elo.mp4");
            let dur = crate::tools::find("ffprobe").map(|f| quiet_command(&f.to_string_lossy())
                .args(["-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0"]).arg(&mp4)
                .output().unwrap().stdout).map(|o| String::from_utf8_lossy(&o).trim().to_string());
            let streams = crate::tools::find("ffprobe").map(|f| quiet_command(&f.to_string_lossy())
                .args(["-v", "error", "-show_entries", "stream=codec_type", "-of", "csv=p=0"]).arg(&mp4)
                .output().unwrap().stdout).map(|o| String::from_utf8_lossy(&o).split_whitespace().collect::<Vec<_>>().join(","));
            println!("  fájl megvan: {}, hossz: {dur:?}, sávok: {streams:?}", mp4.is_file());
            assert!(ev.last().unwrap().contains("\"done\""));
        }
    }

    /// Changing the speed limit during a download (needs network): cargo test korlat_valtas --
    /// --ignored --nocapture
    #[test]
    #[ignore]
    fn korlat_valtas() {
        let debug = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().to_path_buf();
        tools::set_resource_dir(debug);
        let running = Arc::new(Running::default());
        running.set_limit(Some(500_000), 1, &[]);
        let dir = tempfile::tempdir().unwrap();
        let job = JobSpec {
            id: "korlat".into(), url: "https://www.youtube.com/watch?v=aqz-KE-bpKQ".into(),
            folder: dir.path().to_string_lossy().into(), basename: "nagy".into(), kbps: 192,
            height: Some(360), cookie_browser: "Nincs".into(), temp_local: true, ..Default::default()
        };
        let seen = Arc::new(Mutex::new(Vec::<String>::new()));
        let s2 = seen.clone();
        let ch = Channel::new(move |body| {
            if let tauri::ipc::InvokeResponseBody::Json(j) = body { s2.lock().unwrap().push(j) }
            Ok(())
        });
        let r2 = running.clone();
        let worker = std::thread::spawn(move || run_job(&r2, job, ch, &|b: &str| b.to_string()));
        std::thread::sleep(Duration::from_secs(20));
        let before = seen.lock().unwrap().iter().rev().find(|e| e.contains("progress")).cloned();
        println!("0,5 MB/s mellett: {before:?}");
        running.set_limit(Some(3_000_000), 1, &["korlat".into()]);
        std::thread::sleep(Duration::from_secs(20));
        let after = seen.lock().unwrap().iter().rev().find(|e| e.contains("progress")).cloned();
        println!("3 MB/s mellett: {after:?}");
        running.cancel("korlat");
        worker.join().unwrap();
    }

    /// A cancel stays valid between two processes (the next one stops at once) and is cleared when
    /// the task ends (finish).
    #[cfg(unix)]
    #[test]
    fn ragados_megszakitas() {
        let running = Running::default();
        running.cancel("feladat"); // nothing running yet
        let mut cmd = std::process::Command::new("sleep");
        cmd.arg("30");
        tools::own_group(&mut cmd);
        let mut child = cmd.spawn().unwrap();
        let flag = running.add("feladat", child.id());
        assert!(flag.load(Ordering::SeqCst));
        let t0 = Instant::now();
        let _ = child.wait();
        assert!(t0.elapsed() < Duration::from_secs(5), "a folyamat nem állt le");
        running.remove("feladat");
        running.finish("feladat");
        assert!(!running.is_cancelled("feladat"));
    }

    #[test]
    fn hiba_szoveg() {
        assert_eq!(error_text("WARNING: x\nERROR: rossz link\n"), "ERROR: rossz link");
        assert_eq!(error_text("a\nb\nc\nd\n"), "b\nc\nd");
    }
}
