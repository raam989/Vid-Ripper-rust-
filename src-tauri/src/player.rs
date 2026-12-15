//! Playback: mpv (separate process, own window) and the name of the system default player.
//!
//! There is no built-in (ffmpeg based) player: the Rust version targets modern computers, where mpv
//! plays everything.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use regex::Regex;
use serde_json::{Value, json};

use crate::system::quiet_command;
use crate::tools;

const SPEEDS: &str = "0.5 0.75 1.0 1.25 1.5 2.0";

static PLAYER_GEO_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d{2,5})x(\d{2,5})([+-]\d{1,5})([+-]\d{1,5})$").unwrap());

/// The saved window geometry if valid and visible on screen; otherwise None.
pub fn usable_geometry(geo: &str, sw: i64, sh: i64) -> Option<String> {
    let c = PLAYER_GEO_RE.captures(geo)?;
    let n = |i: usize| c[i].parse::<i64>().ok();
    let (w, h, x, y) = (n(1)?, n(2)?, n(3)?, n(4)?);
    let (min_w, min_h) = (480, 320);
    if w < min_w || h < min_h || w > sw + 200 || h > sh + 200 {
        return None;
    }
    if x < -w + 120 || y < -20 || x > sw - 120 || y > sh - 120 {
        return None;
    }
    Some(geo.to_string())
}

/// The open mpv (one at a time: a new playback closes the old one).
pub struct Mpv {
    child: Child,
    conf: PathBuf,
    ipc: String,
}

/// The app's single player state (the background thread sees it too).
pub static PLAYER: LazyLock<PlayerState> = LazyLock::new(PlayerState::default);

#[derive(Default)]
pub struct PlayerState {
    current: Mutex<Option<Mpv>>,
    names: Mutex<HashMap<String, Option<String>>>,
}

impl PlayerState {
    /// Close the previous player (also on exit).
    pub fn close(&self) {
        if let Some(mut old) = self.current.lock().unwrap().take() {
            let _ = old.child.kill();
            let _ = old.child.wait();
            cleanup(&old.conf, &old.ipc);
        }
    }
}

/// Where mpv's config file and control socket go. On Linux /tmp is shared by all users of the
/// machine: there the user's own folder (XDG_RUNTIME_DIR, only they can reach it) is used, if set.
/// On Mac and Windows temp_dir already belongs to the user.
fn private_temp_dir() -> std::path::PathBuf {
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(d) = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).filter(|d| d.is_dir()) {
        return d;
    }
    std::env::temp_dir()
}

/// Write a new file; if it already exists (or a link stands in its place), error: we never
/// overwrite another file.
fn write_new(path: &Path, text: &str) -> std::io::Result<()> {
    use std::io::Write as _;
    std::fs::OpenOptions::new().write(true).create_new(true).open(path)?.write_all(text.as_bytes())
}

fn cleanup(conf: &Path, ipc: &str) {
    let _ = std::fs::remove_file(conf);
    if !cfg!(windows) {
        let _ = std::fs::remove_file(ipc);
    }
}

pub struct PlayOptions<'a> {
    /// the file path, or the video link for online playback
    pub path: &'a str,
    pub title: &'a str,
    pub audio_only: bool,
    pub volume: f64,
    pub geometry: Option<String>,
    /// online playback (no download): mpv fetches the video with yt-dlp
    pub stream: Option<Stream>,
}

/// Online playback options. mpv calls yt-dlp through its own "ytdl_hook" script.
pub struct Stream {
    pub ytdlp: PathBuf,
    /// yt-dlp format selector (for the chosen resolution)
    pub format: String,
    /// yt-dlp options as "key=value" (the form of mpv's --ytdl-raw-options)
    pub raw: Vec<String>,
    pub start: Option<f64>,
    pub end: Option<f64>,
    /// subtitle language (mpv selects this one)
    pub slang: Option<String>,
    /// SponsorBlock segments: always as chapters, skipped only with `skip`
    pub segments: Vec<Segment>,
    pub skip: bool,
}

#[derive(Clone, Debug, serde::Deserialize)]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    /// the player's on-screen text when skipping (e.g. "SponsorBlock: sponsor skipped")
    pub text: String,
    /// the chapter name (e.g. "[SponsorBlock] Sponsor")
    pub chapter: String,
}

/// yt-dlp command line options (e.g. ["--cookies-from-browser", "chrome", "--no-colors"]) in mpv's
/// --ytdl-raw-options form: ["cookies-from-browser=chrome", "no-colors="].
pub fn raw_options(args: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < args.len() {
        let Some(key) = args[i].strip_prefix("--") else {
            i += 1;
            continue;
        };
        match args.get(i + 1).filter(|v| !v.starts_with("--")) {
            Some(value) => {
                out.push(format!("{key}={value}"));
                i += 2;
            }
            None => {
                out.push(format!("{key}="));
                i += 1;
            }
        }
    }
    out
}

/// The segment to skip if playback just entered it: the position is inside the segment and the
/// previous position was before it or in its first second. If the user seeks into the middle of a
/// segment we do not skip (they want to watch it).
fn segment_to_skip(segments: &[Segment], last: Option<f64>, pos: f64) -> Option<&Segment> {
    segments.iter().find(|s| {
        pos >= s.start && pos < s.end - 0.3 && last.is_none_or(|l| l <= pos + 0.05 && l < s.start + 1.0)
    })
}

/// The video's chapters plus the SponsorBlock segments (after a segment the original chapter
/// continues). In mpv's `chapter-list` form: [{"title":..., "time":...}, ...].
fn merged_chapters(original: &[Value], segments: &[Segment]) -> Value {
    let mut list: Vec<(f64, String)> = original
        .iter()
        .filter_map(|c| Some((c.get("time")?.as_f64()?, c.get("title").and_then(Value::as_str).unwrap_or("").to_string())))
        .collect();
    let title_at = |list: &[(f64, String)], t: f64| {
        list.iter().rfind(|(time, _)| *time <= t).map(|(_, title)| title.clone()).unwrap_or_default()
    };
    let base = list.clone();
    for s in segments {
        let after = title_at(&base, s.end);
        list.retain(|(t, _)| *t < s.start || *t >= s.end);
        list.push((s.start, s.chapter.clone()));
        list.push((s.end, after));
    }
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    Value::Array(list.into_iter().map(|(time, title)| json!({"title": title, "time": time})).collect())
}

/// Does mpv know the option (e.g. "target-colorspace-hint"). Older mpv (0.34 on Ubuntu 22.04 /
/// Linux Mint 21) exits with code 1 on an unknown option, so newer options are only passed if
/// `--list-options` lists them. Checked once per path, then remembered.
fn mpv_has_option(mpv: &Path, option: &str) -> bool {
    static CACHE: LazyLock<Mutex<HashMap<PathBuf, String>>> = LazyLock::new(Mutex::default);
    let mut cache = CACHE.lock().unwrap();
    let list = cache.entry(mpv.to_path_buf()).or_insert_with(|| {
        quiet_command(&mpv.to_string_lossy())
            .args(["--no-config", "--list-options"])
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    });
    list.split_whitespace().any(|w| w == format!("--{option}"))
}

/// Start mpv. Err("mpv") if not installed. `on_volume` gets the changed volume every second
/// (0-1.3), `on_early_exit` the exit code if mpv failed right away (missing system file, broken
/// file, bad option). For online playback `on_stream` reports when the picture started (true) or
/// mpv quit before that (false): until then the UI shows "The player is starting…", since fetching
/// a long video can take a while.
pub fn play(
    opts: PlayOptions,
    on_volume: impl Fn(f64) + Send + 'static,
    on_early_exit: impl Fn(i32, String) + Send + 'static,
    on_stream: impl Fn(bool) + Send + 'static,
) -> Result<(), String> {
    let state: &'static PlayerState = &PLAYER;
    let mpv = tools::find_mpv().ok_or("mpv")?;
    state.close();
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let pid = std::process::id();
    let dir = private_temp_dir();
    let conf = dir.join(format!("vidripper_mpv_{pid}_{stamp}.conf"));
    write_new(
        &conf,
        &format!(
            "SPACE cycle pause\nLEFT seek -5\nRIGHT seek 5\nUP add volume 5\n\
             DOWN add volume -5\nm cycle mute\nf cycle fullscreen\nESC set fullscreen no\n\
             ] cycle-values speed {SPEEDS}\n[ cycle-values !reverse speed {SPEEDS}\n\
             p cycle-values window-scale 0.3 1.0 ; cycle ontop\n"
        ),
    )
    .map_err(|e| e.to_string())?;
    let ipc = if cfg!(windows) {
        format!(r"\\.\pipe\vidripper_mpv_{pid}_{stamp}")
    } else {
        dir.join(format!("vidripper_mpv_{pid}_{stamp}.sock")).to_string_lossy().into_owned()
    };
    let volume = (opts.volume * 100.0).round().clamp(0.0, 130.0) as i64;
    let mut args: Vec<String> = vec![
        "--no-config".into(),
        format!("--input-conf={}", conf.to_string_lossy()),
        "--keep-open=yes".into(),
        "--msg-level=all=error".into(),
        "--term-status-msg=".into(),
        format!("--force-media-title={}", opts.title),
        "--hwdec=auto-safe".into(),
        // HDR: the libplacebo output and the display's HDR mode (EDR on Mac); without it HDR looks
        // washed out (converted to SDR). If gpu-next fails, the old gpu is used. (mpv 0.34 has no
        // gpu-next, so gpu is picked from the list)
        "--vo=gpu-next,gpu".into(),
        format!("--volume={volume}"),
        "--autofit-larger=90%x90%".into(),
        "--osd-font-size=64".into(),
        "--sub-font-size=64".into(),
        "--script-opts=osc-scalewindowed=1.5,osc-scalefullscreen=1.5,osc-hidetimeout=4000,osc-fadeduration=400".into(),
    ];
    // exists since mpv 0.35; older ones would not even start with an unknown option
    if mpv_has_option(&mpv, "target-colorspace-hint") {
        args.push("--target-colorspace-hint=yes".into());
    }
    if opts.audio_only {
        args.extend(["--force-window=yes", "--audio-display=embedded-first", "--geometry=560x560"].map(String::from));
    } else if let Some(geo) = &opts.geometry {
        args.push(format!("--geometry={geo}"));
    }
    if let Some(st) = &opts.stream {
        args.push("--ytdl=yes".into());
        args.push(format!("--ytdl-format={}", st.format));
        // "-append" adds a single key=value pair, so the value may contain commas
        args.push(format!("--script-opts-append=ytdl_hook-ytdl_path={}", st.ytdlp.to_string_lossy()));
        args.extend(st.raw.iter().map(|r| format!("--ytdl-raw-options-append={r}")));
        if let Some(start) = st.start {
            args.push(format!("--start={start}"));
        }
        if let Some(end) = st.end {
            args.push(format!("--end={end}"));
        }
        if let Some(lang) = &st.slang {
            args.push(format!("--slang={lang}"));
        }
    }
    args.push(format!("--input-ipc-server={ipc}"));
    args.push("--".into());
    args.push(opts.path.into());
    let mut cmd = quiet_command(&mpv.to_string_lossy());
    // the bundled mpv's Vulkan driver is in the package (on Mac, gathered from Homebrew); the
    // Vulkan loader would only look in the system folders
    if let Some(icd) = tools::bundled_vulkan_driver(&mpv) {
        cmd.env("VK_DRIVER_FILES", &icd).env("VK_ICD_FILENAMES", &icd);
    }
    let mut child = cmd
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    // mpv's error messages (the last few lines), so we know what happened on failure. mpv writes
    // its own messages (e.g. "Error parsing option ...") to stdout, not stderr, so we read both.
    let errors = std::sync::Arc::new(Mutex::new(Vec::<String>::new()));
    let collect = |out: Box<dyn std::io::Read + Send>| {
        let errors = errors.clone();
        std::thread::spawn(move || {
            for line in crate::system::lossy_lines(out) {
                let mut e = errors.lock().unwrap();
                e.push(line);
                if e.len() > 20 {
                    e.remove(0);
                }
            }
        });
    };
    if let Some(out) = child.stdout.take() {
        collect(Box::new(out));
    }
    if let Some(err) = child.stderr.take() {
        collect(Box::new(err));
    }
    let started = Instant::now();
    *state.current.lock().unwrap() = Some(Mpv { child, conf, ipc: ipc.clone() });

    // ask mpv for the volume every second so the app remembers it; also watch whether it exited
    // (report it if it failed right away)
    let start_volume = opts.volume;
    let is_stream = opts.stream.is_some();
    let (segments, skip) = opts.stream.map(|st| (st.segments, st.skip)).unwrap_or_default();
    std::thread::spawn(move || {
        let mut last = start_volume;
        let mut conn: Option<Ipc> = None;
        // online playback: has the picture started (until then an exit counts as an error)
        let mut played = false;
        let mut chapters_done = segments.is_empty();
        let mut last_pos: Option<f64> = None;
        let mut tick: u32 = 0;
        loop {
            // with SponsorBlock segments check the position every 250 ms (for skipping)
            let wait = if conn.is_none() { 100 } else if segments.is_empty() { 1000 } else { 250 };
            std::thread::sleep(Duration::from_millis(wait));
            tick = tick.wrapping_add(1);
            let exited = {
                let mut cur = state.current.lock().unwrap();
                match cur.as_mut() {
                    Some(m) if m.ipc == ipc => match m.child.try_wait() {
                        Ok(Some(status)) => {
                            let m = cur.take().unwrap();
                            cleanup(&m.conf, &m.ipc);
                            Some(status.code())
                        }
                        _ => None,
                    },
                    _ => return, // a new playback started meanwhile, or it was closed
                }
            };
            if let Some(code) = exited {
                if is_stream && !played {
                    on_stream(false);
                }
                // code 4 (quit with q), 0 and negative codes are not errors; for online playback
                // fetching takes time too, so any error before the picture counts
                let early = started.elapsed() < Duration::from_secs(4) || (is_stream && !played);
                if let Some(code) = code
                    && early && code > 0 && code != 4 {
                        std::thread::sleep(Duration::from_millis(100)); // let the last lines arrive
                        let detail = errors.lock().unwrap().join("\n");
                        crate::paths::log_error(&format!("mpv kilépett ({code})"), &detail);
                        on_early_exit(code, detail);
                    }
                return;
            }
            if conn.is_none() {
                if started.elapsed() > Duration::from_secs(5) {
                    continue; // the control channel is not available: only watch for the exit
                }
                conn = Ipc::connect(&ipc);
                continue;
            }
            if is_stream && (!played || !segments.is_empty()) {
                let c = conn.as_mut().unwrap();
                if let Some(pos) = c.get("time-pos").and_then(|v| v.as_f64()) {
                    if !played {
                        on_stream(true);
                    }
                    played = true;
                    if !chapters_done {
                        chapters_done = true;
                        // in older mpv the chapter list is read-only: then we only skip
                        let original = c.get("chapter-list").and_then(|v| v.as_array().cloned()).unwrap_or_default();
                        let _ = c.command(json!(["set_property", "chapter-list", merged_chapters(&original, &segments)]));
                    }
                    if skip
                        && let Some(seg) = segment_to_skip(&segments, last_pos, pos) {
                            let _ = c.command(json!(["seek", seg.end, "absolute"]));
                            let _ = c.command(json!(["show-text", seg.text, 2500]));
                            last_pos = Some(seg.end);
                            continue;
                        }
                    last_pos = Some(pos);
                }
            }
            // ask for the volume once per second
            if wait < 1000 && !tick.is_multiple_of(4) {
                continue;
            }
            if let Some(vol) = conn.as_mut().and_then(|c| c.get("volume")).and_then(|v| v.as_f64()) {
                let v = (vol / 100.0 * 1000.0).round() / 1000.0;
                if (v - last).abs() > 0.004 {
                    last = v;
                    on_volume(v);
                }
            }
        }
    });
    Ok(())
}

/// mpv's control channel (Unix: socket, Windows: named pipe): we read volume and position; for
/// online playback we skip and add chapters.
struct Ipc {
    #[cfg(unix)]
    stream: BufReader<std::os::unix::net::UnixStream>,
    #[cfg(windows)]
    stream: BufReader<std::fs::File>,
    id: u64,
}

impl Ipc {
    fn connect(path: &str) -> Option<Ipc> {
        #[cfg(unix)]
        {
            let s = std::os::unix::net::UnixStream::connect(path).ok()?;
            s.set_read_timeout(Some(Duration::from_millis(500))).ok()?;
            Some(Ipc { stream: BufReader::new(s), id: 0 })
        }
        #[cfg(windows)]
        {
            let f = std::fs::OpenOptions::new().read(true).write(true).open(path).ok()?;
            Some(Ipc { stream: BufReader::new(f), id: 0 })
        }
    }

    fn get(&mut self, prop: &str) -> Option<Value> {
        self.command(json!(["get_property", prop]))
    }

    /// A command (e.g. ["seek", 12.5, "absolute"]); the reply data if successful.
    fn command(&mut self, cmd: Value) -> Option<Value> {
        self.id += 1;
        let msg = json!({"command": cmd, "request_id": self.id}).to_string() + "\n";
        self.stream.get_mut().write_all(msg.as_bytes()).ok()?;
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut line = String::new();
        while Instant::now() < deadline {
            line.clear();
            match self.stream.read_line(&mut line) {
                Ok(0) => return None,
                Ok(_) => {
                    let Ok(d) = serde_json::from_str::<Value>(&line) else { continue };
                    if d.get("request_id").and_then(Value::as_u64) == Some(self.id) {
                        // a successful reply may have no data: then null
                        return (d.get("error").and_then(Value::as_str) == Some("success"))
                            .then(|| d.get("data").cloned().unwrap_or(Value::Null));
                    }
                }
                Err(_) => return None,
            }
        }
        None
    }
}

// ---------- the system's default player ----------

/// Name of the default player for the file type (e.g. "QuickTime Player"), or None. Remembered per
/// extension, because the lookup can be slow.
pub fn default_player_name(path: &str) -> Option<String> {
    let state: &PlayerState = &PLAYER;
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    if let Some(name) = state.names.lock().unwrap().get(&ext) {
        return name.clone();
    }
    let name = query_default_player(path, &ext)
        .map(|n| n.trim().chars().take(28).collect::<String>())
        .filter(|n| !n.is_empty());
    state.names.lock().unwrap().insert(ext, name.clone());
    name
}

#[allow(unused_variables)]
fn query_default_player(path: &str, ext: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        // the file path is passed as an argument (not inside the script), so nothing can break it
        let script = "use framework \"Foundation\"\nuse framework \"AppKit\"\non run argv\n\
            set u to current application's NSURL's fileURLWithPath:(item 1 of argv)\n\
            set a to current application's NSWorkspace's sharedWorkspace()'s URLForApplicationToOpenURL:u\n\
            return (a's lastPathComponent()) as text\nend run\n";
        let mut child = quiet_command("osascript")
            .args(["-", path])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        child.stdin.take()?.write_all(script.as_bytes()).ok()?;
        let out = child.wait_with_output().ok()?;
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !out.status.success() || s.is_empty() {
            return None;
        }
        Some(s.strip_suffix(".app").unwrap_or(&s).to_string())
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::Shell::{ASSOCSTR_FRIENDLYAPPNAME, AssocQueryStringW};
        let wide: Vec<u16> = format!(".{ext}").encode_utf16().chain(std::iter::once(0)).collect();
        let mut buf = [0u16; 260];
        let mut size: u32 = buf.len() as u32;
        // SAFETY: buffer and size are valid, the function writes at most `size` characters
        let hr = unsafe {
            AssocQueryStringW(0, ASSOCSTR_FRIENDLYAPPNAME, wide.as_ptr(), std::ptr::null(), buf.as_mut_ptr(), &mut size)
        };
        if hr != 0 {
            return None;
        }
        let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        return Some(String::from_utf16_lossy(&buf[..end]));
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let mime = match ext {
            "mp4" | "m4v" => "video/mp4",
            "mkv" => "video/x-matroska",
            "webm" => "video/webm",
            "mov" => "video/quicktime",
            "mp3" => "audio/mpeg",
            "m4a" => "audio/mp4",
            "ogg" | "oga" => "audio/ogg",
            "opus" => "audio/ogg",
            "flac" => "audio/flac",
            "wav" => "audio/x-wav",
            _ => return None,
        };
        let out = quiet_command("xdg-mime").args(["query", "default", mime]).output().ok()?;
        let desk = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let base = desk.strip_suffix(".desktop")?;
        let last = base.rsplit('.').next().unwrap_or(base).replace('-', " ");
        // capitalized words, like Python str.title()
        Some(
            last.split(' ')
                .map(|w| {
                    let mut c = w.chars();
                    c.next().map(|f| f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()).unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join(" "),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Default player name (query only): cargo test alap_lejatszo -- --ignored --nocapture
    #[test]
    #[ignore]
    fn alap_lejatszo() {
        let dir = tempfile::tempdir().unwrap();
        for ext in ["mp4", "mp3", "mkv"] {
            let p = dir.path().join(format!("a.{ext}"));
            std::fs::write(&p, b"").unwrap();
            println!("{ext}: {:?}", default_player_name(&p.to_string_lossy()));
        }
    }

    fn seg(start: f64, end: f64) -> Segment {
        Segment { start, end, text: "kihagyva".into(), chapter: "[SponsorBlock] Szponzor".into() }
    }

    #[test]
    fn mpv_kapcsolok() {
        let args: Vec<String> = ["--ignore-config", "--js-runtimes", "deno:C:\\a b\\deno.exe", "--impersonate", "chrome", "--no-colors"]
            .map(String::from).to_vec();
        assert_eq!(raw_options(&args), vec!["ignore-config=", "js-runtimes=deno:C:\\a b\\deno.exe", "impersonate=chrome", "no-colors="]);
    }

    #[test]
    fn atugras() {
        let segs = [seg(10.0, 20.0), seg(50.0, 60.0)];
        assert!(segment_to_skip(&segs, Some(9.8), 10.1).is_some()); // playback reached it
        assert!(segment_to_skip(&segs, None, 10.2).is_some()); // started here
        assert!(segment_to_skip(&segs, Some(30.0), 15.0).is_none()); // seeked into it: leave it
        assert!(segment_to_skip(&segs, Some(14.0), 14.25).is_none()); // already watching it
        assert!(segment_to_skip(&segs, Some(5.0), 5.25).is_none());
        assert_eq!(segment_to_skip(&segs, Some(49.9), 50.1).unwrap().end, 60.0);
    }

    #[test]
    fn fejezetek() {
        let orig = vec![json!({"title": "Eleje", "time": 0.0}), json!({"title": "Közepe", "time": 15.0})];
        let merged = merged_chapters(&orig, &[seg(10.0, 20.0)]);
        let titles: Vec<(f64, &str)> = merged.as_array().unwrap().iter()
            .map(|c| (c["time"].as_f64().unwrap(), c["title"].as_str().unwrap())).collect();
        assert_eq!(titles, vec![(0.0, "Eleje"), (10.0, "[SponsorBlock] Szponzor"), (20.0, "Közepe")]);
    }

    #[test]
    fn ablakhely() {
        assert!(usable_geometry("800x600+100+100", 1920, 1080).is_some());
        assert!(usable_geometry("800x600+1900+100", 1920, 1080).is_none()); // off screen
        assert!(usable_geometry("300x200+100+100", 1920, 1080).is_none()); // too small
        assert!(usable_geometry("rossz", 1920, 1080).is_none());
    }
}
