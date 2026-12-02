//! Saving the download queue: on quit (or crash) the waiting and running downloads are in
//! queue.json and continue at the next start.
//!
//! The file format matches the Python version, so an unfinished queue survives the switch. The UI
//! sends the savable downloads on every change; here they are validated and saved.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::paths;
use crate::settings::save_json;

pub const MAX_JOBS: usize = 120;
const DEFAULT_KBPS: i64 = 192;
const SB_MODES: [&str; 3] = ["remove", "fade", "mark"];
const SB_CATEGORIES: [&str; 8] = [
    "sponsor", "selfpromo", "interaction", "intro", "outro", "preview", "filler", "music_offtopic",
];

fn queue_file() -> std::path::PathBuf {
    paths::app_data_dir().join("queue.json")
}

fn is_http(v: Option<&Value>) -> bool {
    v.and_then(Value::as_str).is_some_and(|s| s.starts_with("http://") || s.starts_with("https://"))
}

fn int(v: Option<&Value>) -> Option<i64> {
    v.and_then(Value::as_i64)
}

/// Validate a saved download. None if the data is bad or the target folder is gone. The output
/// always has all keys, in the same order as the Python version.
pub fn job_from_dict(data: &Value) -> Option<Value> {
    let d = data.as_object()?;
    let url = d.get("url")?.as_str()?;
    let folder = d.get("folder")?.as_str()?;
    let base = d.get("basename")?.as_str()?;
    let base_ok = !base.is_empty()
        && !base.contains('/')
        && !base.contains(std::path::MAIN_SEPARATOR)
        && !base.starts_with('.');
    if !is_http(d.get("url")) || !Path::new(folder).is_dir() || !base_ok {
        return None;
    }
    let height = int(d.get("height"));
    let kbps = int(d.get("kbps")).filter(|k| (32..=320).contains(k)).unwrap_or(DEFAULT_KBPS);
    let source = if is_http(d.get("source_url")) { d["source_url"].clone() } else { json!(url) };
    let text = |k: &str| match d.get(k) {
        Some(Value::String(s)) => json!(s),
        Some(Value::Null) | None => json!(""),
        Some(v) => json!(v.to_string()),
    };
    let duration = d.get("duration").filter(|v| v.is_number()).cloned().unwrap_or(Value::Null);
    let clip = d
        .get("clip")
        .and_then(Value::as_array)
        .filter(|c| c.len() == 2)
        .and_then(|c| Some((c[0].as_f64()?, c[1].as_f64()?)))
        .filter(|(a, b)| 0.0 <= *a && a < b)
        .map(|_| d["clip"].clone())
        .unwrap_or(Value::Null);
    let sub = d.get("sub").filter(|v| v.is_string()).cloned().unwrap_or(Value::Null);
    let sub_pref = d
        .get("sub_pref")
        .and_then(Value::as_str)
        .filter(|s| ["orig", "hu", "en"].contains(s))
        .map(|s| json!(s))
        .unwrap_or(Value::Null);
    let sponsorblock = d
        .get("sponsorblock")
        .and_then(Value::as_array)
        .filter(|sb| sb.len() == 2)
        .and_then(|sb| {
            let mode = sb[0].as_str().filter(|m| SB_MODES.contains(m))?;
            let cats: Vec<&str> = sb[1]
                .as_array()?
                .iter()
                .filter_map(Value::as_str)
                .filter(|c| SB_CATEGORIES.contains(c))
                .collect();
            Some(json!([mode, cats]))
        })
        .unwrap_or(Value::Null);
    let referer = d.get("referer").filter(|v| v.is_string()).cloned().unwrap_or(Value::Null);
    let mut out = Map::new();
    out.insert("url".into(), json!(url));
    out.insert("source_url".into(), source);
    out.insert("height".into(), height.map_or(Value::Null, |h| json!(h)));
    out.insert("folder".into(), json!(folder));
    out.insert("basename".into(), json!(base));
    out.insert("audio".into(), json!(d.get("audio").and_then(Value::as_bool).unwrap_or(false)));
    out.insert("kbps".into(), json!(kbps));
    out.insert("uploader".into(), text("uploader"));
    out.insert("title".into(), text("title"));
    out.insert("hdr".into(), json!(d.get("hdr").and_then(Value::as_bool).unwrap_or(false)));
    out.insert("clip".into(), clip);
    out.insert("sub".into(), sub);
    out.insert("sponsorblock".into(), sponsorblock);
    out.insert("embed_meta".into(), json!(d.get("embed_meta") != Some(&Value::Bool(false))));
    out.insert("upload_date".into(), text("upload_date"));
    out.insert("duration".into(), duration);
    out.insert("lazy".into(), json!(d.get("lazy") == Some(&Value::Bool(true))));
    out.insert("sub_pref".into(), sub_pref);
    out.insert("referer".into(), referer);
    Some(Value::Object(out))
}

/// At startup: the downloads left unfinished last time (validated, at most 120).
pub fn load() -> Vec<Value> {
    let text = match std::fs::read_to_string(queue_file()) {
        Ok(t) => t,
        Err(_) => return Vec::new(),
    };
    let raw: Value = serde_json::from_str(&text).unwrap_or_else(|e| {
        paths::log_error("load_json queue.json", &e.to_string());
        Value::Null
    });
    raw.as_array()
        .map(|list| list.iter().take(MAX_JOBS).filter_map(job_from_dict).collect())
        .unwrap_or_default()
}

pub fn save(jobs: &[Value]) -> bool {
    let clean: Vec<Value> = jobs.iter().filter_map(job_from_dict).collect();
    save_json(&queue_file(), &Value::Array(clean))
}

/// Save in the background, in arrival order. The UI saves several times in quick succession; on
/// separate threads an older state could overwrite a newer one (and a finished download would
/// restart next time). So a single thread saves, and if newer states arrived meanwhile it only
/// writes the latest.
pub fn save_in_background(jobs: Vec<Value>) {
    use std::sync::mpsc::{Sender, channel};
    use std::sync::{LazyLock, Mutex};
    static TX: LazyLock<Mutex<Sender<Vec<Value>>>> = LazyLock::new(|| {
        let (tx, rx) = channel::<Vec<Value>>();
        std::thread::spawn(move || {
            while let Ok(mut jobs) = rx.recv() {
                while let Ok(newer) = rx.try_recv() {
                    jobs = newer;
                }
                save(&jobs);
            }
        });
        Mutex::new(tx)
    });
    let _ = TX.lock().unwrap().send(jobs);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sor_oda_vissza() {
        // Python tests: test_queue_roundtrip / test_queue_rejects_bad_data
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().to_string_lossy().into_owned();
        let job = json!({"url": "https://x.y/v", "folder": folder, "basename": "a_720p",
            "height": 720, "audio": false, "kbps": 999, "title": "Cím", "clip": [10, 20],
            "sponsorblock": ["remove", ["sponsor", "rossz"]], "embed_meta": false});
        let back = job_from_dict(&job).unwrap();
        assert_eq!(back["kbps"], 192);
        assert_eq!(back["source_url"], "https://x.y/v");
        assert_eq!(back["clip"], json!([10, 20]));
        assert_eq!(back["sponsorblock"], json!(["remove", ["sponsor"]]));
        assert_eq!(back["embed_meta"], false);
        // bad data
        assert!(job_from_dict(&json!({"url": "ftp://x", "folder": folder, "basename": "a"})).is_none());
        assert!(job_from_dict(&json!({"url": "https://x", "folder": "/nincs/ilyen", "basename": "a"})).is_none());
        assert!(job_from_dict(&json!({"url": "https://x", "folder": folder, "basename": "../a"})).is_none());
        assert!(job_from_dict(&json!({"url": "https://x", "folder": folder, "basename": ".a"})).is_none());
        assert!(job_from_dict(&json!("szöveg")).is_none());
    }
}
