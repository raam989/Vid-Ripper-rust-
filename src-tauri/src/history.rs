//! History (Library) in history.json and thumbnails in the thumbs/ folder.
//!
//! Entries stay plain JSON objects (like dicts in the Python version), so the Python version's file
//! can be read and written unchanged, and unknown keys are kept.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;
use serde_json::{Value, json};

use crate::paths;
use crate::settings::save_json;
use crate::system::quiet_command;
use crate::tools;

pub const HISTORY_MAX: i64 = 25;
const HIST_PROBE_MAX: usize = 60; // fill in the duration of at most this many old videos per round

static THUMB_NAME_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{16}\.jpg$").unwrap());
static ENTRY_ID_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{12}$").unwrap());

pub fn history_file() -> PathBuf {
    paths::app_data_dir().join("history.json")
}

pub fn thumb_dir() -> PathBuf {
    paths::app_data_dir().join("thumbs")
}

/// History size from the setting: None = unlimited ("all").
pub fn history_cap(limit: &Value) -> Option<usize> {
    match limit {
        Value::String(s) if s == "all" => None,
        v => Some(v.as_u64().unwrap_or(HISTORY_MAX as u64) as usize),
    }
}

/// Permanent id of an entry (12 hex characters).
pub fn new_entry_id() -> String {
    // no cryptographic randomness needed: time plus a counter is unique enough
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    let mix = nanos ^ (COUNTER.fetch_add(1, Ordering::Relaxed).wrapping_mul(0x9E37_79B9_7F4A_7C15))
        ^ (std::process::id() as u64) << 20;
    format!("{:012x}", mix & 0xFFFF_FFFF_FFFF)
}

/// Validate a loaded list: keep only entries with a text name and path; drop invalid thumbnail
/// names; give every entry a unique id.
pub fn clean_history(raw: &Value, limit: Option<usize>) -> Vec<Value> {
    let Some(list) = raw.as_array() else { return Vec::new() };
    let mut seen = HashSet::new();
    let mut items: Vec<Value> = Vec::new();
    for h in list {
        let Some(obj) = h.as_object() else { continue };
        if !(obj.get("name").is_some_and(Value::is_string) && obj.get("path").is_some_and(Value::is_string)) {
            continue;
        }
        let mut obj = obj.clone();
        let thumb_ok = obj.get("thumb").and_then(Value::as_str).is_some_and(|t| THUMB_NAME_RE.is_match(t));
        if !thumb_ok {
            obj.remove("thumb");
        }
        let id = obj.get("id").and_then(Value::as_str).map(String::from);
        let id = match id {
            Some(id) if ENTRY_ID_RE.is_match(&id) && !seen.contains(&id) => id,
            _ => {
                let mut id = new_entry_id();
                while seen.contains(&id) {
                    id = new_entry_id();
                }
                obj.insert("id".into(), json!(id));
                id
            }
        };
        seen.insert(id);
        items.push(Value::Object(obj));
    }
    if let Some(n) = limit {
        items.truncate(n);
    }
    items
}

pub fn load(limit: Option<usize>) -> Vec<Value> {
    let raw = match fs::read_to_string(history_file()) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            paths::log_error("load_json history.json", &e.to_string());
            Value::Null
        }),
        Err(_) => Value::Null,
    };
    clean_history(&raw, limit)
}

pub fn save(history: &[Value]) {
    save_json(&history_file(), &Value::Array(history.to_vec()));
}

/// The new download goes first. Only one entry per file.
pub fn add_entry(history: &[Value], mut entry: Value, limit: Option<usize>) -> Vec<Value> {
    if entry.get("id").and_then(Value::as_str).is_none() {
        entry["id"] = json!(new_entry_id());
    }
    let path = entry.get("path").cloned();
    let mut items = vec![entry];
    items.extend(history.iter().filter(|h| h.get("path") != path.as_ref()).cloned());
    if let Some(n) = limit {
        items.truncate(n);
    }
    items
}

/// Delete thumbnails no history entry refers to.
pub fn prune_thumbs(history: &[Value], dir: &Path) {
    let keep: HashSet<&str> = history.iter().filter_map(|h| h.get("thumb")?.as_str()).collect();
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if THUMB_NAME_RE.is_match(&name) && !keep.contains(name.as_str()) {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// Save a small JPEG copy of the thumbnail (fits 320x180, quality 82, named after the start of its
/// SHA-1, like the Python version). File name or None.
pub fn save_thumb_bytes(data: &[u8], dir: &Path) -> Option<String> {
    use sha1::{Digest, Sha1};
    let img = image::load_from_memory(data).ok()?.to_rgb8();
    let img = image::DynamicImage::ImageRgb8(img).thumbnail(320, 180);
    let hash = Sha1::digest(data);
    let name = format!("{}.jpg", &hex_string(&hash)[..16]);
    fs::create_dir_all(dir).ok()?;
    let mut buf = Cursor::new(Vec::new());
    let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 82);
    img.write_with_encoder(encoder).ok()?;
    fs::write(dir.join(&name), buf.into_inner()).ok()?;
    Some(name)
}

fn hex_string(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Download a thumbnail from a URL and save it.
pub fn save_thumb_from_url(url: &str) -> Option<String> {
    if !(url.starts_with("http://") || url.starts_with("https://")) {
        return None;
    }
    let mut resp = ureq::get(url).call().ok()?;
    let data = resp.body_mut().with_config().limit(10_000_000).read_to_vec().ok()?;
    save_thumb_bytes(&data, &thumb_dir())
}

/// Video duration in seconds (ffprobe), or None.
fn probe_duration(path: &str) -> Option<f64> {
    let ffprobe = tools::find("ffprobe")?;
    let mut cmd = quiet_command(&ffprobe.to_string_lossy());
    cmd.args(["-v", "error", "-show_entries", "format=duration", "-of", "json", path]);
    let out = crate::system::output_with_timeout(&mut cmd, crate::system::PROBE_LIMIT)?;
    let data: Value = serde_json::from_slice(&out).ok()?;
    let d = &data["format"]["duration"];
    d.as_str().and_then(|s| s.parse().ok()).or_else(|| d.as_f64())
}

#[derive(Serialize)]
pub struct CheckResult {
    /// paths of files no longer on disk
    pub missing: Vec<String>,
    /// filled-in durations (0: could not tell, not retried)
    pub lengths: HashMap<String, i64>,
}

/// Check that files exist and fill in missing durations of old entries (at most 60 per round).
/// `probed`: files already checked (each is checked once per run).
pub fn check(history: &[Value], probed: &mut HashSet<String>) -> CheckResult {
    let paths: Vec<&str> = history.iter().filter_map(|e| e.get("path")?.as_str()).filter(|p| !p.is_empty()).collect();
    let missing: HashSet<String> = paths.iter().filter(|p| !Path::new(p).exists()).map(|p| p.to_string()).collect();
    let no_len: Vec<String> = history
        .iter()
        .filter(|e| e.get("duration").is_none())
        .filter_map(|e| e.get("path")?.as_str().map(String::from))
        .filter(|p| !p.is_empty() && !probed.contains(p))
        .take(HIST_PROBE_MAX)
        .collect();
    probed.extend(no_len.iter().cloned());
    let mut lengths = HashMap::new();
    for path in no_len {
        if missing.contains(&path) {
            continue;
        }
        let secs = probe_duration(&path).filter(|d| *d > 0.0).map_or(0, |d| d.round() as i64);
        lengths.insert(path, secs);
    }
    CheckResult { missing: missing.into_iter().collect(), lengths }
}

/// Write the filled-in durations into the entries. true if anything changed.
pub fn apply_lengths(history: &mut [Value], lengths: &HashMap<String, i64>) -> bool {
    let mut changed = false;
    for e in history.iter_mut() {
        let Some(path) = e.get("path").and_then(Value::as_str) else { continue };
        if let Some(secs) = lengths.get(path)
            && e.get("duration").is_none() {
                e["duration"] = json!(secs);
                changed = true;
            }
    }
    changed
}

// ---------- fixing missing files ----------

/// Point an entry to another file (the file's new location): path, file name, folder, size, and the
/// duration again (ffprobe), if it can be found. The title, the link and the rest stay.
pub fn relink(entry: &mut Value, path: &Path) {
    relink_with(entry, path, probe_duration);
}

fn relink_with(entry: &mut Value, path: &Path, probe: impl Fn(&str) -> Option<f64>) {
    let p = path.to_string_lossy().into_owned();
    if let Some(name) = path.file_name() {
        entry["name"] = json!(name.to_string_lossy());
    }
    if let Some(dir) = path.parent() {
        entry["folder"] = json!(dir.to_string_lossy());
    }
    if let Ok(meta) = fs::metadata(path) {
        entry["size"] = json!(meta.len());
    }
    if let Some(secs) = probe(&p).filter(|d| *d > 0.0) {
        entry["duration"] = json!(secs.round() as i64);
    }
    entry["path"] = json!(p);
}

/// A comparable form of the file name: normalized Unicode (NFC), lower case.
fn name_key(name: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    name.nfc().collect::<String>().to_lowercase()
}

/// A missing entry whose file we are looking for.
pub struct Wanted {
    pub id: String,
    /// the file's name (the end of the path)
    pub name: String,
    pub size: Option<u64>,
    pub duration: Option<f64>,
}

impl Wanted {
    /// The entries whose file is missing (`exists`: whether the path exists).
    pub fn from_history(history: &[Value], exists: impl Fn(&str) -> bool) -> Vec<Wanted> {
        history
            .iter()
            .filter_map(|e| {
                let path = e.get("path")?.as_str()?;
                if path.is_empty() || exists(path) {
                    return None;
                }
                let name = path.rsplit(['/', '\\']).next().unwrap_or(path).to_string();
                Some(Wanted {
                    id: e.get("id")?.as_str()?.to_string(),
                    name,
                    size: e.get("size").and_then(Value::as_u64),
                    duration: e.get("duration").and_then(Value::as_f64).filter(|d| *d > 0.0),
                })
            })
            .collect()
    }
}

#[derive(Serialize, Default, Debug)]
pub struct ScanResult {
    /// entry id -> the file found
    pub found: Vec<(String, String)>,
    /// ids with no file of that name
    pub not_found: Vec<String>,
    /// id -> the candidates, if name, size and duration do not decide
    pub ambiguous: Vec<(String, Vec<String>)>,
    /// the user stopped the search
    pub cancelled: bool,
}

/// Stop the search (one search runs at a time).
pub static SCAN_CANCEL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Go through the folder with its subfolders (hidden folders and links are skipped): the paths of
/// the wanted file names, by name. `progress`: number of folders checked.
fn collect_candidates(
    root: &Path,
    keys: &HashSet<String>,
    cancel: &std::sync::atomic::AtomicBool,
    mut progress: impl FnMut(usize),
) -> Option<HashMap<String, Vec<PathBuf>>> {
    use std::sync::atomic::Ordering;
    let mut found: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let mut stack = vec![root.to_path_buf()];
    let mut dirs = 0usize;
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        dirs += 1;
        progress(dirs);
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for e in entries.flatten() {
            let Ok(kind) = e.file_type() else { continue }; // does not follow links
            let name = e.file_name().to_string_lossy().into_owned();
            if kind.is_dir() {
                if !name.starts_with('.') {
                    stack.push(e.path());
                }
            } else if kind.is_file() {
                let key = name_key(&name);
                if keys.contains(&key) {
                    found.entry(key).or_default().push(e.path());
                }
            }
        }
    }
    Some(found)
}

/// The candidate that fits the entry: if there is one, that one; if several, the size, then the
/// duration decides (at most 1.5 s difference). Ok(path), or Err(the remaining candidates).
fn pick_candidate(w: &Wanted, cands: &[PathBuf], probe: &impl Fn(&str) -> Option<f64>) -> Result<PathBuf, Vec<PathBuf>> {
    if cands.len() == 1 {
        return Ok(cands[0].clone());
    }
    let mut left: Vec<PathBuf> = cands.to_vec();
    if let Some(size) = w.size {
        let same: Vec<PathBuf> = left.iter().filter(|p| fs::metadata(p).is_ok_and(|m| m.len() == size)).cloned().collect();
        if !same.is_empty() {
            left = same;
        }
    }
    if left.len() > 1
        && let Some(dur) = w.duration
    {
        let same: Vec<PathBuf> = left
            .iter()
            .filter(|p| probe(&p.to_string_lossy()).is_some_and(|d| (d - dur).abs() <= 1.5))
            .cloned()
            .collect();
        if !same.is_empty() {
            left = same;
        }
    }
    if left.len() == 1 { Ok(left.remove(0)) } else { Err(left) }
}

/// Search a folder for the files of the missing entries. `taken`: existing files already in the
/// Library, these are not matched to another entry.
pub fn scan_folder(
    root: &Path,
    wanted: &[Wanted],
    taken: &HashSet<String>,
    cancel: &std::sync::atomic::AtomicBool,
    progress: impl FnMut(usize),
) -> ScanResult {
    scan_folder_with(root, wanted, taken, cancel, progress, &probe_duration)
}

fn scan_folder_with(
    root: &Path,
    wanted: &[Wanted],
    taken: &HashSet<String>,
    cancel: &std::sync::atomic::AtomicBool,
    progress: impl FnMut(usize),
    probe: &impl Fn(&str) -> Option<f64>,
) -> ScanResult {
    let keys: HashSet<String> = wanted.iter().map(|w| name_key(&w.name)).collect();
    let Some(cands) = collect_candidates(root, &keys, cancel, progress) else {
        return ScanResult { cancelled: true, ..Default::default() };
    };
    let mut result = ScanResult::default();
    let mut picked: Vec<(String, PathBuf)> = Vec::new();
    for w in wanted {
        let list: Vec<PathBuf> = cands
            .get(&name_key(&w.name))
            .map(|v| v.iter().filter(|p| !taken.contains(&*p.to_string_lossy())).cloned().collect())
            .unwrap_or_default();
        if list.is_empty() {
            result.not_found.push(w.id.clone());
            continue;
        }
        match pick_candidate(w, &list, probe) {
            Ok(p) => picked.push((w.id.clone(), p)),
            Err(left) => result.ambiguous.push((w.id.clone(), left.iter().map(|p| p.to_string_lossy().into_owned()).collect())),
        }
    }
    // if two entries would get the same file, neither gets it: the user decides
    let mut count: HashMap<PathBuf, usize> = HashMap::new();
    for (_, p) in &picked {
        *count.entry(p.clone()).or_default() += 1;
    }
    for (id, p) in picked {
        let path = p.to_string_lossy().into_owned();
        if count[&p] > 1 {
            result.ambiguous.push((id, vec![path]));
        } else {
            result.found.push((id, path));
        }
    }
    result
}

// ---------- adding videos from the computer ----------

/// Images and animated images are not videos, even if ffprobe sees a video stream in them.
pub(crate) fn is_media(p: &crate::sponsor::Probe) -> bool {
    let image = p.format_name.split(',').any(|f| f == "image2" || f == "gif" || f.ends_with("_pipe"));
    !image && (p.video.is_some() || p.audio.is_some()) && p.duration > 0.0
}

/// An embedded tag (e.g. title, artist), case-insensitive (mkv writes them in upper case).
fn tag<'a>(p: &'a crate::sponsor::Probe, key: &str) -> Option<&'a str> {
    p.tags.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.trim()).filter(|v| !v.is_empty())
}

/// The entry of a manually added file (`source: "local"`, no link). The title is the embedded
/// title, otherwise the file name without extension; for audio the uploader is the artist.
fn local_entry_from(path: &Path, p: &crate::sponsor::Probe, size: Option<u64>, now: &str) -> Value {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| name.clone());
    let mut e = json!({
        "name": name,
        "path": path.to_string_lossy(),
        "folder": path.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default(),
        "date": now,
        "title": tag(p, "title").unwrap_or(&stem),
        "duration": p.duration.round() as i64,
        "source": "local",
    });
    if let Some(size) = size {
        e["size"] = json!(size);
    }
    if let Some(artist) = tag(p, "artist") {
        e["uploader"] = json!(artist);
    }
    e
}

/// Thumbnail from a frame of the video (at about 10%), for audio from the embedded cover. The saved
/// image's name, or None.
pub(crate) fn frame_thumb(path: &Path, p: &crate::sponsor::Probe) -> Option<String> {
    let ffmpeg = tools::find("ffmpeg")?;
    let grab = |seek: Option<f64>| -> Option<Vec<u8>> {
        let mut cmd = quiet_command(&ffmpeg.to_string_lossy());
        cmd.args(["-v", "error"]);
        if let Some(t) = seek {
            cmd.args(["-ss", &format!("{t:.2}")]);
        }
        cmd.arg("-i")
            .arg(path)
            .args(["-map", "0:v:0", "-frames:v", "1", "-vf", "scale=640:-2", "-f", "image2pipe", "-c:v", "png", "-"]);
        let out = crate::system::output_with_timeout(&mut cmd, crate::system::FRAME_LIMIT)?;
        Some(out).filter(|d| !d.is_empty())
    };
    let data = if p.video.is_some() {
        grab(Some(p.duration * 0.1)).or_else(|| grab(None))?
    } else if p.cover.is_some() {
        grab(None)?
    } else {
        return None;
    };
    save_thumb_bytes(&data, &thumb_dir())
}

/// The entry of a local file (ffprobe + thumbnail). Err("notmedia") if it is not video or audio.
pub fn local_entry(path: &Path, now: &str) -> Result<Value, String> {
    let p = crate::sponsor::probe(path).filter(is_media).ok_or("notmedia")?;
    let size = fs::metadata(path).ok().map(|m| m.len());
    let mut e = local_entry_from(path, &p, size, now);
    if let Some(thumb) = frame_thumb(path, &p) {
        e["thumb"] = json!(thumb);
    }
    Ok(e)
}

/// Python-style ISO time (local time, to the second, no time zone), like nowIso in the UI.
pub fn now_iso() -> String {
    chrono::Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn azonositok() {
        // Python test: test_history_ids
        let raw = json!([{"name": "a", "path": "/a"}, {"name": "b", "path": "/b", "id": "zz"},
            {"name": "c", "path": "/c", "id": "0123456789ab"},
            {"name": "d", "path": "/d", "id": "0123456789ab"}, {"name": 5, "path": "/e"}]);
        let items = clean_history(&raw, None);
        assert_eq!(items.len(), 4);
        let ids: HashSet<&str> = items.iter().map(|h| h["id"].as_str().unwrap()).collect();
        assert_eq!(ids.len(), 4);
        assert!(ids.iter().all(|i| ENTRY_ID_RE.is_match(i)));
        assert_eq!(items[2]["id"], "0123456789ab");
        let new = add_entry(&items, json!({"name": "e", "path": "/e"}), None);
        assert!(new[0]["id"].is_string());
        assert_eq!(new.len(), 5);
    }

    #[test]
    fn ugyanaz_a_fajl_egyszer() {
        let items = vec![json!({"name": "a", "path": "/a", "id": "000000000001"})];
        let new = add_entry(&items, json!({"name": "a2", "path": "/a"}), Some(25));
        assert_eq!(new.len(), 1);
        assert_eq!(new[0]["name"], "a2");
        let capped = add_entry(&new, json!({"name": "b", "path": "/b"}), Some(1));
        assert_eq!(capped.len(), 1);
    }

    #[test]
    fn hibas_bélyegkép_nev() {
        let items = clean_history(&json!([{"name": "a", "path": "/a", "thumb": "../x.jpg"}]), None);
        assert!(items[0].get("thumb").is_none());
    }

    #[test]
    fn bélyegkép_mentese() {
        let dir = tempfile::tempdir().unwrap();
        let mut png = Cursor::new(Vec::new());
        image::RgbImage::new(640, 480).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let name = save_thumb_bytes(png.get_ref(), dir.path()).unwrap();
        assert!(THUMB_NAME_RE.is_match(&name));
        let img = image::open(dir.path().join(&name)).unwrap();
        assert_eq!((img.width(), img.height()), (240, 180)); // fits 320x180, keeping the aspect ratio
        prune_thumbs(&[], dir.path());
        assert!(!dir.path().join(&name).exists());
    }

    /// Real thumbnail download (needs network): cargo test belyegkep_linkrol -- --ignored
    #[test]
    #[ignore]
    fn belyegkep_linkrol() {
        for url in ["https://i.ytimg.com/vi_webp/aqz-KE-bpKQ/maxresdefault.webp",
                    "https://i.ytimg.com/vi/jNQXAC9IVRw/hqdefault.jpg"] {
            let mut resp = ureq::get(url).call().unwrap();
            let data = resp.body_mut().read_to_vec().unwrap();
            let dir = tempfile::tempdir().unwrap();
            let name = save_thumb_bytes(&data, dir.path());
            println!("{url}: {name:?}");
            assert!(name.is_some());
        }
    }

    fn write(path: &Path, bytes: usize) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, vec![0u8; bytes]).unwrap();
    }

    fn wanted(id: &str, name: &str, size: Option<u64>, duration: Option<f64>) -> Wanted {
        Wanted { id: id.into(), name: name.into(), size, duration }
    }

    #[test]
    fn uj_hely_beallitasa() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("uj").join("Videó.mp4");
        write(&file, 1234);
        let mut e = json!({"id": "000000000001", "name": "regi.mp4", "path": "/nincs/regi.mp4",
            "title": "Cím", "url": "https://x", "duration": 10});
        relink_with(&mut e, &file, |_| Some(61.6));
        assert_eq!(e["path"], file.to_string_lossy().as_ref());
        assert_eq!(e["name"], "Videó.mp4");
        assert_eq!(e["folder"], dir.path().join("uj").to_string_lossy().as_ref());
        assert_eq!(e["size"], 1234);
        assert_eq!(e["duration"], 62);
        assert_eq!(e["title"], "Cím");
        assert_eq!(e["url"], "https://x");
        // if the duration cannot be found, the old one stays
        relink_with(&mut e, &file, |_| None);
        assert_eq!(e["duration"], 62);
    }

    #[test]
    fn hianyzok_listaja() {
        let h = vec![json!({"id": "000000000001", "name": "a.mp4", "path": "/x/a.mp4", "size": 5, "duration": 3}),
            json!({"id": "000000000002", "name": "b.mp4", "path": "C:\\v\\b.mp4"}),
            json!({"id": "000000000003", "name": "c.mp4", "path": "/van/c.mp4"})];
        let w = Wanted::from_history(&h, |p| p == "/van/c.mp4");
        assert_eq!(w.len(), 2);
        assert_eq!((w[0].name.as_str(), w[0].size, w[0].duration), ("a.mp4", Some(5), Some(3.0)));
        assert_eq!(w[1].name, "b.mp4");
    }

    #[test]
    fn mappa_atkeresese() {
        use std::sync::atomic::AtomicBool;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        // unambiguous name (different case, decomposed accents: NAS)
        write(&root.join("al/mappa/Video\u{0301}.MP4"), 10);
        // two with the same name: the size decides
        write(&root.join("x/ket.mp4"), 100);
        write(&root.join("y/ket.mp4"), 200);
        // two with the same name and size: the duration decides
        write(&root.join("x/hossz.mp4"), 50);
        write(&root.join("y/hossz.mp4"), 50);
        // two with the same name, nothing decides
        write(&root.join("x/ketes.mp4"), 7);
        write(&root.join("y/ketes.mp4"), 7);
        // no search in hidden folders
        write(&root.join(".rejtett/rejtett.mp4"), 1);
        // a file already in the Library is not matched
        write(&root.join("foglalt.mp4"), 1);
        let ws = vec![
            wanted("1", "Videó.mp4", None, None),
            wanted("2", "ket.mp4", Some(200), None),
            wanted("3", "hossz.mp4", Some(50), Some(30.0)),
            wanted("4", "ketes.mp4", Some(7), None),
            wanted("5", "rejtett.mp4", None, None),
            wanted("6", "foglalt.mp4", None, None),
            wanted("7", "nincs.mp4", None, None),
        ];
        let taken: HashSet<String> = [root.join("foglalt.mp4").to_string_lossy().into_owned()].into();
        let probe = |p: &str| Some(if p.contains("/y/") || p.contains("\\y\\") { 30.4 } else { 12.0 });
        let mut dirs = 0;
        let r = scan_folder_with(root, &ws, &taken, &AtomicBool::new(false), |n| dirs = n, &probe);
        let found: HashMap<&str, &str> = r.found.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        assert!(found["1"].ends_with("o\u{0301}.MP4"));
        let folder_of = |p: &str| Path::new(p).parent().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(folder_of(found["2"]), "y");
        assert_eq!(folder_of(found["3"]), "y");
        assert_eq!(found.len(), 3);
        assert_eq!(r.ambiguous.len(), 1);
        assert_eq!(r.ambiguous[0].0, "4");
        assert_eq!(r.ambiguous[0].1.len(), 2);
        let mut nf = r.not_found.clone();
        nf.sort();
        assert_eq!(nf, ["5", "6", "7"]);
        assert!(!r.cancelled);
        assert!(dirs >= 5);
        // no result when stopped
        let r = scan_folder_with(root, &ws, &taken, &AtomicBool::new(true), |_| {}, &probe);
        assert!(r.cancelled && r.found.is_empty());
    }

    /// Real duration with ffprobe on a generated 3 s video (needs ffmpeg):
    /// cargo test uj_hely_ffprobeval -- --ignored
    #[test]
    #[ignore]
    fn uj_hely_ffprobeval() {
        tools::use_debug_tools();
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("proba.mp4");
        let ffmpeg = tools::find("ffmpeg").expect("ffmpeg");
        let ok = quiet_command(&ffmpeg.to_string_lossy())
            .args(["-v", "error", "-f", "lavfi", "-i", "testsrc=duration=3:size=320x180:rate=25", "-y"])
            .arg(&file)
            .status()
            .unwrap()
            .success();
        assert!(ok);
        let mut e = json!({"id": "000000000001", "name": "x.mp4", "path": "/nincs/x.mp4"});
        relink(&mut e, &file);
        assert_eq!(e["duration"], 3);
        assert!(e["size"].as_u64().unwrap() > 0);
    }

    fn probe_of(format: &str, video: bool, audio: bool, duration: f64, tags: &[(&str, &str)]) -> crate::sponsor::Probe {
        crate::sponsor::Probe {
            format_name: format.into(),
            duration,
            video: video.then(|| (1920, 1080, 25.0, "yuv420p".into(), 0)),
            audio: audio.then_some(48000),
            tags: tags.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn mediafajl_e() {
        assert!(is_media(&probe_of("mov,mp4,m4a,3gp,3g2,mj2", true, true, 10.0, &[])));
        assert!(is_media(&probe_of("mp3", false, true, 10.0, &[])));
        assert!(!is_media(&probe_of("image2", true, false, 0.04, &[])));
        assert!(!is_media(&probe_of("png_pipe", true, false, 0.0, &[])));
        assert!(!is_media(&probe_of("gif", true, false, 2.0, &[])));
        assert!(!is_media(&probe_of("matroska,webm", false, false, 10.0, &[])));
        assert!(!is_media(&probe_of("mp3", false, true, 0.0, &[])));
    }

    #[test]
    fn helyi_bejegyzes() {
        let path = Path::new("/videok/Nyaralás 2024.mkv");
        let e = local_entry_from(path, &probe_of("matroska,webm", true, true, 61.6, &[("TITLE", "Balaton")]), Some(99), "2026-12-15T10:00:00");
        assert_eq!(e["name"], "Nyaralás 2024.mkv");
        assert_eq!(e["folder"], "/videok");
        assert_eq!(e["title"], "Balaton");
        assert_eq!(e["duration"], 62);
        assert_eq!(e["size"], 99);
        assert_eq!(e["source"], "local");
        assert_eq!(e["date"], "2026-12-15T10:00:00");
        assert!(e.get("url").is_none() && e.get("uploader").is_none());
        // without a title the file name, for audio the artist is the uploader
        let e = local_entry_from(Path::new("/z/dal.mp3"), &probe_of("mp3", false, true, 3.0, &[("title", " "), ("artist", "Előadó")]), None, "x");
        assert_eq!(e["title"], "dal");
        assert_eq!(e["uploader"], "Előadó");
        assert!(e.get("size").is_none());
        // the Python version accepts it too (name and path are strings)
        assert_eq!(clean_history(&json!([e]), None).len(), 1);
    }

    /// Real files (needs ffmpeg): video with a title, audio without a cover, an image (rejected):
    /// cargo test helyi_fajlok_valodi -- --ignored --nocapture
    #[test]
    #[ignore]
    fn helyi_fajlok_valodi() {
        tools::use_debug_tools();
        let data = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("VIDRIPPER_DATA_DIR", data.path()) };
        let dir = tempfile::tempdir().unwrap();
        let ffmpeg = tools::find("ffmpeg").expect("ffmpeg");
        let make = |args: &[&str], name: &str| {
            let ok = quiet_command(&ffmpeg.to_string_lossy()).args(["-v", "error"]).args(args).arg("-y")
                .arg(dir.path().join(name)).status().unwrap().success();
            assert!(ok, "{name}");
            dir.path().join(name)
        };
        let video = make(&["-f", "lavfi", "-i", "testsrc=duration=4:size=640x360:rate=25", "-f", "lavfi", "-i",
            "sine=duration=4", "-shortest", "-metadata", "title=Próba cím"], "v.mp4");
        let audio = make(&["-f", "lavfi", "-i", "sine=duration=3"], "a.mp3");
        let image = make(&["-f", "lavfi", "-i", "testsrc=size=64x64", "-frames:v", "1"], "k.png");
        let e = local_entry(&video, "now").unwrap();
        println!("{e}");
        assert_eq!(e["title"], "Próba cím");
        assert_eq!(e["duration"], 4);
        let thumb = e["thumb"].as_str().expect("thumb");
        assert!(thumb_dir().join(thumb).is_file());
        let a = local_entry(&audio, "now").unwrap();
        assert_eq!(a["duration"], 3);
        assert!(a.get("thumb").is_none());
        assert_eq!(local_entry(&image, "now").unwrap_err(), "notmedia");
    }

    #[test]
    fn ket_bejegyzes_egy_fajl() {
        use std::sync::atomic::AtomicBool;
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("a.mp4"), 3);
        let ws = vec![wanted("1", "a.mp4", None, None), wanted("2", "A.mp4", None, None)];
        let r = scan_folder_with(dir.path(), &ws, &HashSet::new(), &AtomicBool::new(false), |_| {}, &|_| None);
        assert!(r.found.is_empty());
        assert_eq!(r.ambiguous.len(), 2);
    }

    #[test]
    fn meret_korlat() {
        assert_eq!(history_cap(&json!("all")), None);
        assert_eq!(history_cap(&json!(0)), Some(0));
        assert_eq!(history_cap(&json!(50)), Some(50));
    }
}
