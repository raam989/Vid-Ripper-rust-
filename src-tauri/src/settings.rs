//! settings.json handling.
//!
//! Settings are kept as a JSON object (`Map<String, Value>`) instead of a fixed Rust struct, like
//! the dict in the Python version. Two reasons: the file stays key-for-key identical to the Python
//! version, and `history_limit` can be a number or "all", which needs no extra type this way.
//! `sanitize` filters bad values: anything invalid is replaced by the default, and it never
//! crashes.

use std::fs;
use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::paths;

pub type Settings = Map<String, Value>;

pub const MIN_SIZE: (i64, i64) = (760, 720); // 540 + the 220 sidebar
pub const DEFAULT_SIZE: (i64, i64) = (860, 820);
const RECENT_MAX: usize = 5;
const HISTORY_MAX: i64 = 25;
const MAX_PARALLEL: i64 = 3;
const PARALLEL_CUSTOM_MAX: i64 = 50;
const SPEED_LIMIT_DEFAULT: i64 = 5;
const SPEED_CUSTOM_RANGE: (f64, f64) = (0.1, 1000.0);
const SB_DEFAULT: [&str; 3] = ["sponsor", "selfpromo", "interaction"];
const SB_CATEGORIES: [&str; 8] = [
    "sponsor", "selfpromo", "interaction", "intro", "outro", "preview", "filler", "music_offtopic",
];
const SB_MODES: [&str; 3] = ["remove", "fade", "mark"];
const NAME_STYLES: [&str; 4] = ["date_title", "title", "uploader_title", "title_date"];
const LANGUAGES: [&str; 3] = ["hu", "en", "de"];
const THEME_MODES: [&str; 3] = ["dark", "light", "system"];
const THEME_STYLES: [&str; 4] = ["VD", "PH", "YT", "TV"];
const TOAST_ANIMS: [&str; 3] = ["fade", "slide", "none"];
const PLAYER_ENGINES: [&str; 2] = ["mpv", "builtin"];

// LazyLock compiles the pattern once, on first use (like Python re.compile).
static GEOMETRY_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d+)x(\d+)\+(-?\d+)\+(-?\d+)$").unwrap());
static PLAYER_GEO_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d{2,5}x\d{2,5}[+-]\d{1,5}[+-]\d{1,5}$").unwrap());
static HEX32: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{32}$").unwrap());
static HEX64: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[0-9a-f]{64}$").unwrap());

/// Only a real integer (Python isinstance(x, int); 3.0 is not one).
fn as_int(v: Option<&Value>) -> Option<i64> {
    v.and_then(|v| v.as_i64().or_else(|| v.as_u64().and_then(|u| i64::try_from(u).ok())))
}

/// A number (integer or float), but not a boolean.
fn as_num(v: Option<&Value>) -> Option<f64> {
    v.and_then(Value::as_f64)
}

fn as_str(v: Option<&Value>) -> Option<&str> {
    v.and_then(Value::as_str)
}

pub fn valid_lock(lock: Option<&Value>) -> bool {
    let Some(obj) = lock.and_then(Value::as_object) else { return false };
    let (Some(salt), Some(hash), Some(iters)) =
        (as_str(obj.get("salt")), as_str(obj.get("hash")), as_int(obj.get("iters")))
    else {
        return false;
    };
    (1000..=5_000_000).contains(&iters) && HEX32.is_match(salt) && HEX64.is_match(hash)
}

/// Default values, in the same order as the Python version.
pub fn defaults(default_folder: &str) -> Settings {
    let v = json!({
        "cookie_browser": "Nincs", "folder": default_folder, "geometry": null,
        "recent_folders": [], "theme": "system", "style": "VD",
        "history_lock": null, "notify_popup": true, "notify_sound": true, "toast_anim": "fade",
        "history_limit": HISTORY_MAX, "temp_local": true, "temp_dir": null,
        "seen_version": null, "player_volume": 1.0, "player_engine": "mpv",
        "player_geom_video": null, "player_geom_audio": null, "language": "auto",
        "embed_metadata": true, "sb_mode": "remove", "sb_categories": SB_DEFAULT,
        "speed_limit": SPEED_LIMIT_DEFAULT, "speed_limit_on": false,
        "speed_custom": false, "max_parallel": MAX_PARALLEL, "parallel_custom": false,
        "name_style": "date_title",
        // new settings of the Rust version: the SponsorBlock fade times (seconds) and caption ("" =
        // the default text in the app's language)
        "sb_fade_before": 1.0, "sb_card_seconds": 2.0, "sb_fade_after": 1.0, "sb_card_text": "",
        // animation of the Library cards (opening, enlarging the thumbnail)
        "card_anim": true,
        // merging: transition ("none" | "fade"), length of the fade (seconds), and the common size
        // for different videos ("largest" | "first" | a height as text, e.g. "1080")
        "merge_transition": "none", "merge_fade_seconds": 1.0, "merge_scale_mode": "largest",
        // merge while downloading: keep the separate videos
        "merge_keep_parts": false
    });
    match v {
        Value::Object(m) => m,
        _ => unreachable!(),
    }
}

/// Validate saved settings: an invalid value falls back to the default.
pub fn sanitize(raw: &Value, default_folder: &str) -> Settings {
    let mut out = defaults(default_folder);
    let Some(raw) = raw.as_object() else { return out };
    let get = |k: &str| raw.get(k);
    let mut set = |k: &str, v: Value| {
        out.insert(k.to_string(), v);
    };

    if let Some(list) = get("recent_folders").and_then(Value::as_array) {
        let folders: Vec<Value> = list
            .iter()
            .filter(|f| f.as_str().is_some_and(|s| !s.is_empty()))
            .take(RECENT_MAX)
            .cloned()
            .collect();
        set("recent_folders", Value::Array(folders));
    }
    // the old "browser" key is ignored on purpose (it may hold the old automatic "safari")
    if let Some(b) = as_str(get("cookie_browser")).filter(|b| crate::browsers::known().contains(b)) {
        set("cookie_browser", json!(b));
    }
    if let Some(b) = get("embed_metadata").and_then(Value::as_bool) {
        set("embed_metadata", json!(b));
    }
    if let Some(lim) = as_num(get("speed_limit"))
        && (SPEED_CUSTOM_RANGE.0..=SPEED_CUSTOM_RANGE.1).contains(&lim) {
            set("speed_limit", get("speed_limit").unwrap().clone());
        }
    if let Some(par) = as_int(get("max_parallel"))
        && (0..=PARALLEL_CUSTOM_MAX).contains(&par) {
            set("max_parallel", json!(par)); // 0: unlimited
        }
    for key in ["parallel_custom", "speed_custom"] {
        if get(key) == Some(&Value::Bool(true)) {
            set(key, json!(true));
        }
    }
    if let Some(b) = get("speed_limit_on").and_then(Value::as_bool) {
        set("speed_limit_on", json!(b));
    }
    let one_of = |key: &str, allowed: &[&str]| -> Option<Value> {
        as_str(get(key)).filter(|v| allowed.contains(v)).map(|v| json!(v))
    };
    for (key, allowed) in [
        ("name_style", &NAME_STYLES[..]),
        ("sb_mode", &SB_MODES[..]),
        ("theme", &THEME_MODES[..]),
        ("toast_anim", &TOAST_ANIMS[..]),
        ("player_engine", &PLAYER_ENGINES[..]),
    ] {
        if let Some(v) = one_of(key, allowed) {
            set(key, v);
        }
    }
    if let Some(list) = get("sb_categories").and_then(Value::as_array) {
        let cats: Vec<Value> = list
            .iter()
            .filter(|c| c.as_str().is_some_and(|s| SB_CATEGORIES.contains(&s)))
            .cloned()
            .collect();
        set("sb_categories", Value::Array(cats));
    }
    if let Some(lang) = as_str(get("language"))
        && (lang == "auto" || LANGUAGES.contains(&lang)) {
            set("language", json!(lang));
        }
    if let Some(v) = one_of("style", &THEME_STYLES) {
        set("style", v);
    } else if get("incognito") == Some(&Value::Bool(true)) {
        set("style", json!("YT")); // the YT theme replaces the old incognito mode
    }
    for key in ["notify_popup", "notify_sound", "card_anim"] {
        if get(key) == Some(&Value::Bool(false)) {
            set(key, json!(false));
        }
    }
    if valid_lock(get("history_lock")) {
        let lock = get("history_lock").unwrap();
        set(
            "history_lock",
            json!({"salt": lock["salt"], "hash": lock["hash"], "iters": lock["iters"]}),
        );
    }
    if let Some(dir) = as_str(get("temp_dir")).filter(|d| !d.trim().is_empty()) {
        set("temp_dir", json!(dir)); // a missing folder is noticed when it is used
    }
    for key in ["player_geom_video", "player_geom_audio"] {
        if let Some(g) = as_str(get(key)).filter(|g| PLAYER_GEO_RE.is_match(g)) {
            set(key, json!(g));
        }
    }
    // mpv allows volume up to 130%
    if let Some(vol) = as_num(get("player_volume")).filter(|v| (0.0..=1.3).contains(v)) {
        set("player_volume", json!(vol));
    }
    if let Some(seen) = as_str(get("seen_version")).filter(|s| !s.is_empty()) {
        set("seen_version", json!(seen.chars().take(20).collect::<String>()));
    }
    if get("temp_local") == Some(&Value::Bool(false)) {
        set("temp_local", json!(false));
    }
    match get("history_limit") {
        Some(Value::String(s)) if s == "all" => set("history_limit", json!("all")),
        v => {
            if let Some(n) = as_int(v).filter(|n| [0, 25, 50, 100].contains(n)) {
                set("history_limit", json!(n));
            }
        }
    }
    for (key, max) in [("sb_fade_before", 5.0), ("sb_card_seconds", 10.0), ("sb_fade_after", 5.0)] {
        if let Some(v) = as_num(get(key)).filter(|v| (0.0..=max).contains(v)) {
            set(key, json!((v * 10.0).round() / 10.0));
        }
    }
    if get("merge_keep_parts") == Some(&Value::Bool(true)) {
        set("merge_keep_parts", json!(true));
    }
    if let Some(v) = one_of("merge_transition", &["none", "fade"]) {
        set("merge_transition", v);
    }
    if let Some(v) = as_num(get("merge_fade_seconds")).filter(|v| (0.2..=5.0).contains(v)) {
        set("merge_fade_seconds", json!((v * 10.0).round() / 10.0));
    }
    if let Some(v) = one_of("merge_scale_mode", &["largest", "first", "2160", "1440", "1080", "720", "480"]) {
        set("merge_scale_mode", v);
    }
    if let Some(text) = as_str(get("sb_card_text")) {
        set("sb_card_text", json!(text.trim().chars().take(80).collect::<String>()));
    }
    if let Some(folder) = as_str(get("folder")).filter(|f| Path::new(f).is_dir()) {
        set("folder", json!(folder));
    }
    if let Some(geo) = as_str(get("geometry"))
        && valid_geometry(geo).is_some() {
            set("geometry", json!(geo));
        }
    out
}

/// "WxH+X+Y" -> (width, height, x, y), if the window has a sensible size and position.
pub fn valid_geometry(geo: &str) -> Option<(i64, i64, i64, i64)> {
    let c = GEOMETRY_RE.captures(geo)?;
    let n = |i: usize| c[i].parse::<i64>().ok();
    let (w, h, x, y) = (n(1)?, n(2)?, n(3)?, n(4)?);
    let ok = (MIN_SIZE.0..=4000).contains(&w)
        && (MIN_SIZE.1..=3000).contains(&h)
        && -w + 100 < x
        && x < 8000
        && (0..5000).contains(&y);
    ok.then_some((w, h, x, y))
}

pub fn settings_file() -> std::path::PathBuf {
    paths::app_data_dir().join("settings.json")
}

/// Load and validate. Defaults if the file is missing or broken.
pub fn load() -> Settings {
    let folder = paths::default_download_folder().to_string_lossy().into_owned();
    let path = settings_file();
    let raw = match fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            paths::log_error("load_json settings.json", &e.to_string());
            Value::Null
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Value::Null,
        Err(e) => {
            paths::log_error("load_json settings.json", &e.to_string());
            Value::Null
        }
    };
    sanitize(&raw, &folder)
}

/// Safe save: write a temp file first, then rename it.
pub fn save_json(path: &Path, data: &Value) -> bool {
    let result = (|| -> std::io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        let text = serde_json::to_string_pretty(data).map_err(std::io::Error::other)?;
        fs::write(&tmp, text)?;
        fs::rename(&tmp, path)
    })();
    if let Err(e) = &result {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        paths::log_error(&format!("save_json {name}"), &e.to_string());
    }
    result.is_ok()
}

pub fn save(settings: &Settings) -> bool {
    save_json(&settings_file(), &Value::Object(settings.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const DL: &str = "/nincs/ilyen/mappa";

    #[test]
    fn hibas_bemenetre_alapertek() {
        assert_eq!(sanitize(&Value::Null, DL), defaults(DL));
        assert_eq!(sanitize(&json!([1, 2]), DL), defaults(DL));
        let s = sanitize(&json!({"theme": "kék", "style": 5, "max_parallel": 3.0,
                                 "history_limit": true, "speed_limit": 0}), DL);
        assert_eq!(s["theme"], "system");
        assert_eq!(s["style"], "VD");
        assert_eq!(s["max_parallel"], 3);
        assert_eq!(s["history_limit"], 25);
        assert_eq!(s["speed_limit"], 5);
    }

    #[test]
    fn ervenyes_ertekek_maradnak() {
        let s = sanitize(&json!({"theme": "dark", "style": "TV", "max_parallel": 0,
            "history_limit": "all", "speed_limit": 2.5, "language": "de",
            "sb_categories": ["intro", "rossz"], "recent_folders": ["/a", "", 3, "/b"],
            "player_volume": 1.3, "seen_version": "5.2", "notify_sound": false}), DL);
        assert_eq!(s["theme"], "dark");
        assert_eq!(s["style"], "TV");
        assert_eq!(s["max_parallel"], 0);
        assert_eq!(s["history_limit"], "all");
        assert_eq!(s["speed_limit"], 2.5);
        assert_eq!(s["language"], "de");
        assert_eq!(s["sb_categories"], json!(["intro"]));
        assert_eq!(s["recent_folders"], json!(["/a", "/b"]));
        assert_eq!(s["player_volume"], 1.3);
        assert_eq!(s["notify_sound"], false);
    }

    #[test]
    fn sponsorblock_attunes_beallitasai() {
        let s = sanitize(&json!({"sb_fade_before": 0.55, "sb_card_seconds": 99, "sb_fade_after": "x",
                                 "sb_card_text": "  Reklám kivágva  "}), DL);
        assert_eq!(s["sb_fade_before"], 0.6);
        assert_eq!(s["sb_card_seconds"], 2.0);
        assert_eq!(s["sb_fade_after"], 1.0);
        assert_eq!(s["sb_card_text"], "Reklám kivágva");
    }

    #[test]
    fn osszefuzes_beallitasai() {
        let s = sanitize(&json!({"merge_transition": "fade", "merge_fade_seconds": 1.26, "merge_scale_mode": "720"}), DL);
        assert_eq!((s["merge_transition"].clone(), s["merge_fade_seconds"].clone(), s["merge_scale_mode"].clone()), (json!("fade"), json!(1.3), json!("720")));
        assert_eq!(sanitize(&json!({"merge_keep_parts": true}), DL)["merge_keep_parts"], true);
        assert_eq!(sanitize(&json!({"merge_keep_parts": "igen"}), DL)["merge_keep_parts"], false);
        let s = sanitize(&json!({"merge_transition": "x", "merge_fade_seconds": 9, "merge_scale_mode": 720}), DL);
        assert_eq!((s["merge_transition"].clone(), s["merge_fade_seconds"].clone(), s["merge_scale_mode"].clone()), (json!("none"), json!(1.0), json!("largest")));
    }

    #[test]
    fn regi_inkognito_yt_tema() {
        assert_eq!(sanitize(&json!({"incognito": true}), DL)["style"], "YT");
        assert_eq!(sanitize(&json!({"incognito": true, "style": "PH"}), DL)["style"], "PH");
    }

    #[test]
    fn ablak_helye() {
        assert!(valid_geometry("860x820+100+50").is_some());
        assert!(valid_geometry("500x820+100+50").is_none()); // smaller than the minimum
        assert!(valid_geometry("860x820+9000+50").is_none()); // off screen
        assert!(valid_geometry("860x820+-700+50").is_some());
        assert!(valid_geometry("860x820+-800+50").is_none());
    }

    #[test]
    fn jelszo_formatum() {
        let ok = json!({"salt": "0".repeat(32), "hash": "a".repeat(64), "iters": 200000});
        assert!(valid_lock(Some(&ok)));
        let bad = json!({"salt": "0".repeat(32), "hash": "A".repeat(64), "iters": 200000});
        assert!(!valid_lock(Some(&bad)));
        let s = sanitize(&json!({"history_lock": ok}), DL);
        assert_eq!(s["history_lock"]["iters"], 200000);
    }

    #[test]
    fn mentes_es_visszaolvasas() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut s = defaults(DL);
        s.insert("style".into(), json!("PH"));
        assert!(save_json(&path, &Value::Object(s.clone())));
        let back: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(sanitize(&back, DL), s);
        // the key order matches the Python version
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.find("cookie_browser").unwrap() < text.find("name_style").unwrap());
    }
}
