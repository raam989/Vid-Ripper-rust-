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
    let out = quiet_command(&ffprobe.to_string_lossy())
        .args(["-v", "error", "-show_entries", "format=duration", "-of", "json", path])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let data: Value = serde_json::from_slice(&out.stdout).ok()?;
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

    #[test]
    fn meret_korlat() {
        assert_eq!(history_cap(&json!("all")), None);
        assert_eq!(history_cap(&json!(0)), Some(0));
        assert_eq!(history_cap(&json!(50)), Some(50));
    }
}
