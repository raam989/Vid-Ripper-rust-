//! Things computed from the video info: file name, resolutions, size estimate, partial files.
//!
//! `info` is the output of yt-dlp -J (serde_json::Value), the same structure the Python version got
//! from the yt_dlp library, so the functions port almost line by line.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

static BAD_CHARS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"[\\/:*?"<>|\x00-\x1f]"#).unwrap());
static SPACES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").unwrap());
static UNDERSCORES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"_{2,}").unwrap());
static DATE8: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d{8}$").unwrap());
static HEIGHT_TEXT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\d{3,4})\s*[xX]\s*(\d{3,4})|(\d{3,4})p\b").unwrap());
static SPLIT_STREAM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\.f[\w-]+\.\w+$").unwrap());

pub const SUB_EXTS: [&str; 6] = [".srt", ".vtt", ".ass", ".ttml", ".srv3", ".json3"];
const SIDE_EXTS: [&str; 7] = [".jpg", ".jpeg", ".png", ".webp", ".json", ".description", ".txt"];

/// Text field (missing or non-text is empty).
pub fn s<'a>(info: &'a Value, key: &str) -> &'a str {
    info.get(key).and_then(Value::as_str).unwrap_or("")
}

/// Number field (0 and missing are None, like Python's "or" pattern).
pub fn num(info: &Value, key: &str) -> Option<f64> {
    info.get(key).and_then(Value::as_f64).filter(|v| *v != 0.0)
}

/// Remove characters that do not belong in a file name, spaces become underscores.
pub fn clean_name_part(text: &str) -> String {
    let text = BAD_CHARS.replace_all(text, "");
    let text = SPACES.replace_all(text.trim(), "_");
    let text = UNDERSCORES.replace_all(&text, "_");
    text.trim_matches(|c| c == '.' || c == '_').to_string()
}

/// Upload date as yyyy_mm_dd. Today if unknown.
pub fn upload_date_prefix(info: &Value) -> String {
    let mut d = s(info, "upload_date");
    if d.is_empty() {
        d = s(info, "release_date");
    }
    if DATE8.is_match(d) {
        return format!("{}_{}_{}", &d[..4], &d[4..6], &d[6..]);
    }
    let ts = num(info, "timestamp").or_else(|| num(info, "release_timestamp"));
    if let Some(dt) = ts.and_then(|ts| chrono::DateTime::from_timestamp(ts as i64, 0)) {
        return dt.format("%Y_%m_%d").to_string();
    }
    chrono::Local::now().format("%Y_%m_%d").to_string()
}

/// Saved file name without extension, by default: yyyy_mm_dd_video_title_1080p (the resolution only
/// for video, not audio).
pub fn build_basename(info: &Value, height: Option<i64>, hdr: bool, style: &str) -> String {
    let mut title = clean_name_part(s(info, "title"));
    if title.is_empty() {
        title = "nevtelen_video".into();
    }
    let base = match style {
        "title" => title,
        "uploader_title" => {
            let mut who = s(info, "uploader");
            if who.is_empty() {
                who = s(info, "channel");
            }
            let who = clean_name_part(who);
            if who.is_empty() { title } else { format!("{who}_{title}") }
        }
        "title_date" => format!("{title}_{}", upload_date_prefix(info)),
        _ => format!("{}_{title}", upload_date_prefix(info)),
    };
    let cut: String = base.chars().take(150).collect();
    let mut base = cut.trim_end_matches(['.', '_']).to_string();
    if base.is_empty() {
        base = "nevtelen_video".into();
    }
    let name = match height {
        Some(h) => format!("{base}_{h}p"),
        None => base,
    };
    if hdr { name + "_HDR" } else { name }
}

/// Height of a format; if missing, taken from the resolution text (1280x720, 720p).
pub fn format_height(f: &Value) -> Option<i64> {
    if let Some(h) = f.get("height").and_then(Value::as_f64).filter(|h| *h > 0.0) {
        return Some(h as i64);
    }
    for key in ["resolution", "format_note", "format_id", "format"] {
        let text = match f.get(key) {
            Some(Value::String(t)) => t.clone(),
            Some(Value::Null) | None => continue,
            Some(v) => v.to_string(),
        };
        if let Some(c) = HEIGHT_TEXT.captures(&text) {
            let m = c.get(2).or_else(|| c.get(3))?;
            return m.as_str().parse().ok();
        }
    }
    None
}

fn formats(info: &Value) -> &[Value] {
    info.get("formats").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[])
}

fn codec(f: &Value, key: &str) -> Option<String> {
    f.get(key).and_then(Value::as_str).map(String::from)
}

fn is_video(f: &Value) -> bool {
    codec(f, "vcodec").as_deref() != Some("none")
}

fn has_audio(f: &Value) -> bool {
    !matches!(codec(f, "acodec").as_deref(), None | Some("none"))
}

/// (resolutions in descending order, whether there is any downloadable video)
pub fn video_heights(info: &Value) -> (Vec<i64>, bool) {
    let fs = formats(info);
    let audio_ext = ["m4a", "mp3", "opus", "ogg"];
    let video: Vec<&Value> = fs
        .iter()
        .filter(|f| is_video(f) && !(has_audio(f) && audio_ext.contains(&s(f, "ext"))))
        .collect();
    let set: BTreeSet<i64> = video.iter().filter_map(|f| format_height(f)).collect();
    let heights: Vec<i64> = set.into_iter().rev().collect();
    let has_video = !video.is_empty() || (fs.is_empty() && !s(info, "url").is_empty());
    (heights, has_video)
}

/// Is the video format HDR (yt-dlp's dynamic_range field: HDR10, HLG, HDR10+, DV).
pub fn is_hdr_format(f: &Value) -> bool {
    let dr = s(f, "dynamic_range").to_uppercase();
    !matches!(codec(f, "vcodec").as_deref(), None | Some("none")) && !dr.is_empty() && dr != "SDR"
}

/// Resolutions available in HDR, descending (empty if no HDR).
pub fn hdr_heights(info: &Value) -> Vec<i64> {
    let set: BTreeSet<i64> = formats(info).iter().filter(|f| is_hdr_format(f)).filter_map(format_height).collect();
    set.into_iter().rev().collect()
}

/// yt-dlp format selector for HDR: HDR video up to the height, otherwise the normal one.
pub fn hdr_format_selector(height: Option<i64>) -> String {
    let lim = height.map(|h| format!("[height<=?{h}]")).unwrap_or_default();
    format!("bv*[dynamic_range!=SDR]{lim}+ba/bv*{lim}+ba/b{lim}/b")
}

// ---------- subtitles ----------

/// A selectable subtitle: the key is "lang" or "auto:lang". The UI builds the label (translated):
/// `lang` is the language code, `kind` is "manual", "auto" (automatic in the original language) or
/// "auto_tr" (automatic translation), `name` the fallback name for an unknown language.
#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct SubChoice {
    pub key: String,
    pub lang: String,
    pub kind: &'static str,
    pub name: String,
}

const KNOWN_SUB_LANGS: [&str; 27] = [
    "hu", "en", "de", "fr", "es", "it", "pt", "nl", "pl", "cs", "sk", "ro", "ru", "uk", "hr", "sr",
    "sv", "fi", "da", "no", "tr", "el", "ja", "ko", "zh", "ar", "hi",
];

fn sub_fallback_name(formats: &Value) -> String {
    formats
        .as_array()
        .and_then(|l| l.iter().find_map(|f| f.get("name").and_then(Value::as_str)))
        .unwrap_or("")
        .to_string()
}

/// Downloadable subtitles of the video. From the automatic ones only the original language and the
/// Hungarian translation are listed; the other hundred languages would just get in the way.
pub fn subtitle_choices(info: &Value) -> Vec<SubChoice> {
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    if let Some(subs) = info.get("subtitles").and_then(Value::as_object) {
        // Hungarian first, then by name (the code for unknown languages)
        let mut codes: Vec<&String> = subs.keys().collect();
        let sort_name = |c: &str| {
            let base = c.split('-').next().unwrap_or(c).to_lowercase();
            if KNOWN_SUB_LANGS.contains(&base.as_str()) { c.to_lowercase() } else { sub_fallback_name(&subs[c]).to_lowercase() }
        };
        codes.sort_by_key(|c| (c.split('-').next() != Some("hu"), sort_name(c)));
        for code in codes {
            let list = &subs[code];
            if code == "live_chat" || list.as_array().is_none_or(|l| l.is_empty()) {
                continue;
            }
            out.push(SubChoice { key: code.clone(), lang: code.clone(), kind: "manual", name: sub_fallback_name(list) });
            seen.insert(code.split('-').next().unwrap_or(code).to_string());
        }
    }
    let empty = serde_json::Map::new();
    let auto = info.get("automatic_captions").and_then(Value::as_object).unwrap_or(&empty);
    let language = s(info, "language");
    let mut picks: Vec<(String, String)> = auto
        .keys()
        .filter(|c| c.ends_with("-orig"))
        .map(|c| (c.clone(), c[..c.len() - 5].to_string()))
        .collect();
    if picks.is_empty() && !language.is_empty() && auto.contains_key(language) {
        picks.push((language.to_string(), language.to_string()));
    }
    if auto.contains_key("hu") && picks.iter().all(|(_, l)| l != "hu") {
        picks.push(("hu".into(), "hu".into()));
    }
    for (code, lang) in picks {
        let base = lang.split('-').next().unwrap_or(&lang).to_string();
        if seen.contains(&base) || auto.get(&code).and_then(Value::as_array).is_none_or(|l| l.is_empty()) {
            continue;
        }
        let is_orig = code.ends_with("-orig") || code == language;
        out.push(SubChoice {
            key: format!("auto:{code}"),
            lang,
            kind: if is_orig { "auto" } else { "auto_tr" },
            name: String::new(),
        });
    }
    out
}

/// For playlists: the subtitle key chosen per video for the wanted language ("orig": the video's
/// original language, "hu", "en"), or None. The uploader's own subtitles win.
pub fn pick_subtitle(info: &Value, pref: &str) -> Option<String> {
    if !["orig", "hu", "en"].contains(&pref) {
        return None;
    }
    let choices: Vec<String> = subtitle_choices(info).into_iter().map(|c| c.key).collect();
    let manual: Vec<&String> = choices.iter().filter(|k| !k.starts_with("auto:")).collect();
    let auto: Vec<&String> = choices.iter().filter(|k| k.starts_with("auto:")).collect();
    let lang = s(info, "language").split('-').next().unwrap_or("").to_lowercase();
    let want = if pref == "orig" { lang } else { pref.to_string() };
    let base = |k: &str| k.split('-').next().unwrap_or(k).to_lowercase();
    if !want.is_empty() {
        if let Some(k) = manual.iter().find(|k| base(k) == want) {
            return Some(k.to_string());
        }
        if let Some(k) = auto.iter().find(|k| base(&k[5..]) == want) {
            return Some(k.to_string());
        }
    }
    if pref == "orig" {
        return auto.iter().find(|k| k.ends_with("-orig")).map(|k| k.to_string());
    }
    None
}

/// Delete subtitle files downloaded next to the video (when a failed download is deleted, or on
/// cancel).
pub fn delete_subtitle_files(folder: &Path, basename: &str) -> usize {
    let Ok(entries) = fs::read_dir(folder) else { return 0 };
    let prefix = format!("{basename}.");
    let mut count = 0;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with(&prefix) && ends_with_any(&name, &SUB_EXTS) && fs::remove_file(e.path()).is_ok() {
            count += 1;
        }
    }
    count
}

// ---------- playlists and channels ----------

#[derive(serde::Serialize, Clone, Debug)]
pub struct PlaylistEntry {
    pub url: String,
    pub title: String,
    pub uploader: String,
    pub duration: Option<f64>,
}

/// A simple list of the videos in a playlist (or channel). Tabs, private and deleted videos are
/// skipped. The title is empty if missing (the UI shows "Untitled video").
pub fn collect_playlist_entries(info: &Value, max: usize) -> Vec<PlaylistEntry> {
    fn walk(info: &Value, entries: Option<&Value>, depth: u32, seen: &mut BTreeSet<String>, out: &mut Vec<PlaylistEntry>) {
        for e in entries.and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
            if !e.is_object() {
                continue;
            }
            if e.get("entries").is_some_and(|x| !x.is_null()) && depth < 2 {
                walk(info, e.get("entries"), depth + 1, seen, out);
                continue;
            }
            let key = s(e, "ie_key");
            if key.ends_with("Tab") || s(e, "_type") == "playlist" {
                continue;
            }
            let mut url = s(e, "url").to_string();
            if url.is_empty() {
                url = s(e, "webpage_url").to_string();
            }
            if url.is_empty() && !s(e, "id").is_empty() && key.to_lowercase() == "youtube" {
                url = format!("https://www.youtube.com/watch?v={}", s(e, "id"));
            }
            if !(url.starts_with("http://") || url.starts_with("https://")) || seen.contains(&url) {
                continue;
            }
            let title = s(e, "title").to_string();
            if title == "[Private video]" || title == "[Deleted video]" {
                continue;
            }
            seen.insert(url.clone());
            let uploader = [s(e, "uploader"), s(e, "channel"), s(info, "uploader"), s(info, "channel")]
                .into_iter()
                .find(|x| !x.is_empty())
                .unwrap_or("")
                .to_string();
            out.push(PlaylistEntry { url, title, uploader, duration: num(e, "duration") });
        }
    }
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    walk(info, info.get("entries"), 0, &mut seen, &mut out);
    out.truncate(max);
    out
}

/// For a channel home page: the link of the "Videos" tab, if the list only has tabs.
pub fn find_videos_tab(info: &Value) -> Option<String> {
    info.get("entries")?.as_array()?.iter().find_map(|e| {
        let url = s(e, "url");
        url.trim_end_matches('/').ends_with("/videos").then(|| url.to_string())
    })
}

// ---------- media sniffing (unknown sites) ----------

static MEDIA_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)https?://[^"'\s<>\\]+?\.(?:m3u8|mp4)(?:\?[^"'\s<>\\]*)?"#).unwrap()
});
static IFRAME_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)<iframe[^>]+?src=["']([^"']+)["']"#).unwrap());
const JUNK_WORDS: [&str; 7] = ["preview", "trailer", "thumb", "sample", "teaser", "poster", "sprite"];

/// Video file links (m3u8, mp4) from a page's source, including escaped (\/) forms. Preview clips
/// go to the end, m3u8 to the front.
pub fn find_media_urls(text: &str) -> Vec<String> {
    let text = text.replace("\\/", "/").replace("\\u0026", "&").replace("&amp;", "&").replace("\\u002F", "/");
    let mut urls: Vec<String> = Vec::new();
    for m in MEDIA_RE.find_iter(&text) {
        let u = m.as_str().to_string();
        if !urls.contains(&u) {
            urls.push(u);
        }
    }
    // stable sort: (is preview, is not m3u8)
    urls.sort_by_key(|u| {
        let low = u.to_lowercase();
        (JUNK_WORDS.iter().any(|w| low.contains(w)), !low.contains(".m3u8"))
    });
    urls
}

/// Scan the page and its iframes for video links. `fetch(url, referer)` returns the page text (or
/// None).
pub fn sniff_media_urls(fetch: impl Fn(&str, Option<&str>) -> Option<String>, page_url: &str, max_pages: usize) -> Vec<String> {
    let mut found: Vec<String> = Vec::new();
    let mut queue: std::collections::VecDeque<(String, Option<String>, u32)> = [(page_url.to_string(), None, 0)].into();
    let mut done = BTreeSet::new();
    while let Some((url, referer, depth)) = queue.pop_front() {
        if done.len() >= max_pages {
            break;
        }
        if !done.insert(url.clone()) {
            continue;
        }
        let Some(text) = fetch(&url, referer.as_deref()) else { continue };
        for u in find_media_urls(&text) {
            if !found.contains(&u) {
                found.push(u);
            }
        }
        if depth < 2 {
            for c in IFRAME_RE.captures_iter(&text).take(4) {
                let src = c[1].replace("&amp;", "&");
                if let Some(next) = join_url(&url, &src)
                    && (next.starts_with("http://") || next.starts_with("https://")) {
                        queue.push_back((next, Some(url.clone()), depth + 1));
                    }
            }
        }
    }
    found
}

/// Resolve a relative link against the page URL (a simple urljoin).
fn join_url(base: &str, href: &str) -> Option<String> {
    if href.starts_with("http://") || href.starts_with("https://") {
        return Some(href.to_string());
    }
    let scheme_end = base.find("://")? + 3;
    let scheme = &base[..scheme_end - 3];
    if let Some(rest) = href.strip_prefix("//") {
        return Some(format!("{scheme}://{rest}"));
    }
    let host_end = base[scheme_end..].find('/').map_or(base.len(), |i| scheme_end + i);
    if href.starts_with('/') {
        return Some(format!("{}{href}", &base[..host_end]));
    }
    let path = &base[..base.rfind('/').filter(|i| *i >= host_end).unwrap_or(base.len())];
    Some(format!("{path}/{href}"))
}

/// Size of a format: (bytes, exact), or None if unknown.
fn format_bytes(f: &Value, duration: Option<f64>) -> Option<(f64, bool)> {
    if let Some(v) = num(f, "filesize") {
        return Some((v, true));
    }
    if let Some(v) = num(f, "filesize_approx") {
        return Some((v, false));
    }
    match (num(f, "tbr"), duration) {
        (Some(tbr), Some(d)) => Some((tbr * 1000.0 / 8.0 * d, false)),
        _ => None,
    }
}

/// Estimated download size at the chosen resolution: (bytes, exact) or None.
pub fn estimate_size(info: &Value, height: i64, hdr: bool) -> Option<(f64, bool)> {
    let fs = formats(info);
    let duration = num(info, "duration");
    let mut videos: Vec<&Value> = fs
        .iter()
        .filter(|f| format_height(f) == Some(height) && is_video(f) && (!hdr || is_hdr_format(f)))
        .collect();
    if !hdr {
        // for a normal download ignore the HDR variant if there is a normal one
        let sdr: Vec<&Value> = videos.iter().copied().filter(|f| !is_hdr_format(f)).collect();
        if !sdr.is_empty() {
            videos = sdr;
        }
    }
    let key = |f: &&Value| (s(f, "ext") == "mp4", num(f, "tbr").unwrap_or(0.0));
    // like Python max(), which returns the first largest: on a tie the earlier one stays
    let video = videos.iter().copied().reduce(|a, b| {
        if key(&b).partial_cmp(&key(&a)) == Some(std::cmp::Ordering::Greater) { b } else { a }
    })?;
    let (mut size, mut exact) = format_bytes(video, duration)?;
    if codec(video, "acodec").as_deref() == Some("none") {
        // a separate audio track is needed too
        let audios: Vec<&Value> = fs.iter().filter(|f| !is_video(f) && has_audio(f)).collect();
        let akey = |f: &&Value| {
            (s(f, "ext") == "m4a", num(f, "abr").or_else(|| num(f, "tbr")).unwrap_or(0.0))
        };
        let audio = audios.iter().copied().reduce(|a, b| {
            if akey(&b).partial_cmp(&akey(&a)) == Some(std::cmp::Ordering::Greater) { b } else { a }
        });
        if let Some((a_size, a_exact)) = audio.and_then(|a| format_bytes(a, duration)) {
            size += a_size;
            exact = exact && a_exact;
        }
    }
    Some((size, exact))
}

/// A free file name: if taken, _2, _3 ... is added (otherwise yt-dlp would skip it as "already
/// downloaded" and the old file would look finished).
pub fn unique_basename(folder: &Path, basename: &str, ext: &str, taken: &[String]) -> String {
    let used = |name: &str| {
        taken.iter().any(|t| t == name) || folder.join(format!("{name}{ext}")).exists()
    };
    if !used(basename) {
        return basename.to_string();
    }
    let mut n = 2;
    while used(&format!("{basename}_{n}")) {
        n += 1;
    }
    format!("{basename}_{n}")
}

fn ends_with_any(name: &str, exts: &[&str]) -> bool {
    let low = name.to_lowercase();
    exts.iter().any(|e| low.ends_with(e))
}

/// Is this a partial (temporary) yt-dlp file of this download. Never touches a finished
/// basename.mp4 from earlier.
pub fn is_partial_file(name: &str, basename: &str) -> bool {
    let Some(suffix) = name.strip_prefix(basename) else { return false };
    if !suffix.starts_with('.') {
        return false;
    }
    if ends_with_any(suffix, &SUB_EXTS) {
        return false; // a subtitle, not a piece of the video
    }
    if suffix.ends_with(".part") || suffix.ends_with(".ytdl") || suffix.contains(".part-Frag") {
        return true;
    }
    if suffix.starts_with(".temp.") {
        return true;
    }
    SPLIT_STREAM.is_match(suffix) // separate video and audio tracks, e.g. .f137.mp4
}

/// Delete the partial files, return how many were deleted.
pub fn delete_partial_files(folder: &Path, basename: &str) -> usize {
    let Ok(entries) = fs::read_dir(folder) else { return 0 };
    let mut count = 0;
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if is_partial_file(&name, basename) && fs::remove_file(e.path()).is_ok() {
            count += 1;
        }
    }
    count
}

/// Path of the finished file. If the expected name is missing, the newest matching file.
pub fn find_output_file(folder: &Path, basename: &str, ext: &str) -> PathBuf {
    let path = folder.join(format!("{basename}{ext}"));
    if path.exists() {
        return path;
    }
    let prefix = format!("{basename}.");
    let found: Vec<(std::time::SystemTime, PathBuf)> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let ok = name.starts_with(&prefix)
                && !is_partial_file(&name, basename)
                && !ends_with_any(&name, &SUB_EXTS)
                && !ends_with_any(&name, &SIDE_EXTS);
            let mtime = e.metadata().and_then(|m| m.modified()).ok()?;
            ok.then(|| (mtime, e.path()))
        })
        .collect();
    // the newest
    found.into_iter().max_by_key(|(t, _)| *t).map(|(_, p)| p).unwrap_or(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn nev_stilusok() {
        // Python test: test_name_styles
        let info = json!({"title": "Szép nap", "uploader": "Csati", "upload_date": "20260102"});
        assert_eq!(build_basename(&info, Some(1080), false, "date_title"), "2026_01_02_Szép_nap_1080p");
        assert_eq!(build_basename(&info, Some(1080), false, "title"), "Szép_nap_1080p");
        assert_eq!(build_basename(&info, None, false, "uploader_title"), "Csati_Szép_nap");
        assert_eq!(build_basename(&info, Some(720), true, "title_date"), "Szép_nap_2026_01_02_720p_HDR");
    }

    #[test]
    fn nev_tisztitas() {
        assert_eq!(clean_name_part("  a/b: c?  d__e. "), "ab_c_d_e");
        assert_eq!(build_basename(&json!({"title": "///"}), None, false, "title"), "nevtelen_video");
        let long = "x".repeat(200);
        assert_eq!(build_basename(&json!({"title": long}), None, false, "title").len(), 150);
    }

    #[test]
    fn felbontasok() {
        let info = json!({"formats": [
            {"vcodec": "avc1", "acodec": "none", "height": 1080},
            {"vcodec": "avc1", "acodec": "none", "height": 720},
            {"vcodec": "none", "acodec": "mp4a", "ext": "m4a"},
            {"vcodec": "avc1", "acodec": "none", "resolution": "640x360"},
        ]});
        assert_eq!(video_heights(&info), (vec![1080, 720, 360], true));
        assert_eq!(video_heights(&json!({"url": "x"})), (vec![], true));
    }

    #[test]
    fn meret_szovegbol() {
        // Python test: test_estimate_size_from_text_height
        let info = json!({"duration": 10, "formats": [{"format_id": "x", "resolution": "1280x720",
            "vcodec": "h264", "acodec": "aac", "filesize": 1000}]});
        assert_eq!(estimate_size(&info, 720, false), Some((1000.0, true)));
    }

    #[test]
    fn meret_kulon_hanggal() {
        let info = json!({"duration": 100, "formats": [
            {"height": 1080, "vcodec": "avc1", "acodec": "none", "ext": "mp4", "filesize": 5000},
            {"vcodec": "none", "acodec": "mp4a", "ext": "m4a", "tbr": 128},
        ]});
        assert_eq!(estimate_size(&info, 1080, false), Some((5000.0 + 1_600_000.0, false)));
    }

    #[test]
    fn felirat_valasztas() {
        // Python test: test_pick_subtitle
        let info = json!({"language": "en",
            "subtitles": {"hu": [{"ext": "vtt"}], "en": [{"ext": "vtt"}]},
            "automatic_captions": {"de-orig": [{"ext": "vtt"}], "hu": [{"ext": "vtt"}]}});
        assert_eq!(pick_subtitle(&info, "hu").as_deref(), Some("hu"));
        assert_eq!(pick_subtitle(&info, "orig").as_deref(), Some("en"));
        assert_eq!(pick_subtitle(&info, "none"), None);
        let auto_only = json!({"automatic_captions": {"de-orig": [{"ext": "vtt"}], "hu": [{"ext": "vtt"}]}});
        assert_eq!(pick_subtitle(&auto_only, "orig").as_deref(), Some("auto:de-orig"));
        assert_eq!(pick_subtitle(&auto_only, "hu").as_deref(), Some("auto:hu"));
        assert_eq!(pick_subtitle(&auto_only, "en"), None);
        let keys: Vec<String> = subtitle_choices(&info).into_iter().map(|c| c.key).collect();
        assert_eq!(keys, ["hu", "en", "auto:de-orig"]); // Hungarian first; no auto:hu because of the manual hu
    }

    #[test]
    fn hdr_csak_a_sajat_felbontasan() {
        // Python test: test_hdr_only_on_its_height
        let info = json!({"formats": [{"height": 2160, "vcodec": "vp9", "dynamic_range": "HDR10"},
                                      {"height": 1080, "vcodec": "avc1", "dynamic_range": "SDR"}]});
        assert_eq!(hdr_heights(&info), vec![2160]);
        assert_eq!(hdr_format_selector(Some(2160)),
            "bv*[dynamic_range!=SDR][height<=?2160]+ba/bv*[height<=?2160]+ba/b[height<=?2160]/b");
    }

    #[test]
    fn lejatszasi_lista() {
        let info = json!({"uploader": "Csatorna", "entries": [
            {"url": "https://www.youtube.com/watch?v=a", "title": "A", "duration": 60},
            {"id": "b", "ie_key": "Youtube", "title": "B"},
            {"url": "https://x/tab", "ie_key": "YoutubeTab"},
            {"url": "https://www.youtube.com/watch?v=c", "title": "[Private video]"},
            {"url": "https://www.youtube.com/watch?v=a", "title": "A újra"},
            {"entries": [{"url": "https://y/z", "title": "Mély"}]}]});
        let e = collect_playlist_entries(&info, 100);
        let urls: Vec<&str> = e.iter().map(|x| x.url.as_str()).collect();
        assert_eq!(urls, ["https://www.youtube.com/watch?v=a", "https://www.youtube.com/watch?v=b", "https://y/z"]);
        assert_eq!(e[0].uploader, "Csatorna");
        assert_eq!(collect_playlist_entries(&info, 1).len(), 1);
        let tabs = json!({"entries": [{"url": "https://www.youtube.com/@x/videos/"}]});
        assert_eq!(find_videos_tab(&tabs).as_deref(), Some("https://www.youtube.com/@x/videos/"));
    }

    #[test]
    fn media_linkek() {
        let html = r#"<video src="https:\/\/cdn.x\/preview.mp4"></video> "https://cdn.x/v.mp4?t=1" 'https://cdn.x/main.m3u8'"#;
        assert_eq!(find_media_urls(html), ["https://cdn.x/main.m3u8", "https://cdn.x/v.mp4?t=1", "https://cdn.x/preview.mp4"]);
        let pages = |u: &str, _r: Option<&str>| match u {
            "https://a.hu/oldal" => Some(r#"<iframe src="/beagyazott"></iframe>"#.to_string()),
            "https://a.hu/beagyazott" => Some("https://cdn.a.hu/x.m3u8".to_string()),
            _ => None,
        };
        assert_eq!(sniff_media_urls(pages, "https://a.hu/oldal", 6), ["https://cdn.a.hu/x.m3u8"]);
        assert_eq!(join_url("https://a.hu/x/y.html", "z.html").as_deref(), Some("https://a.hu/x/z.html"));
        assert_eq!(join_url("https://a.hu/x", "//b.hu/q").as_deref(), Some("https://b.hu/q"));
    }

    #[test]
    fn felkesz_fajlok() {
        // Python test: test_is_partial_file
        assert!(is_partial_file("a.mp4.part", "a"));
        assert!(is_partial_file("a.f137.mp4", "a"));
        assert!(!is_partial_file("a.mp4", "a"));
        assert!(!is_partial_file("a.en.srt", "a"));
        assert!(!is_partial_file("ab.mp4.part", "a"));
    }

    #[test]
    fn egyedi_nev() {
        // Python test: test_unique_basename
        let d = tempfile::tempdir().unwrap();
        for n in ["a.mp4", "a_2.mp4"] {
            fs::write(d.path().join(n), "").unwrap();
        }
        assert_eq!(unique_basename(d.path(), "a", ".mp4", &[]), "a_3");
        assert_eq!(unique_basename(d.path(), "a", ".mp3", &[]), "a");
        assert_eq!(unique_basename(d.path(), "b", ".mp4", &["b".into()]), "b_2");
    }

    #[test]
    fn kesz_fajl_keresese() {
        // Python test: test_find_output_file_skips_side_files
        let d = tempfile::tempdir().unwrap();
        fs::write(d.path().join("v.webm"), "").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        for n in ["v.en.srt", "v.jpg"] {
            fs::write(d.path().join(n), "").unwrap();
        }
        assert!(find_output_file(d.path(), "v", ".mp4").ends_with("v.webm"));
    }
}
