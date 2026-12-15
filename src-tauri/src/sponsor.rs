//! SponsorBlock: segments marked by viewers in YouTube videos (sponsor.ajay.app), and cutting with
//! fades.
//!
//! yt-dlp itself does the plain cut and the chapter marking. The cut with fades runs here, after
//! the download: each removed segment is replaced by a fade out (the start of the removed part), a
//! black card with a caption, then a fade in (the end of the removed part). The times and the
//! caption can be set in Settings. If it fails, a plain cut is done (without re-encoding the
//! video).

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;

use serde_json::Value;

use crate::system::quiet_command;
use crate::tools;
use crate::ytdlp::Running;

pub const API: &str = "https://sponsor.ajay.app";
pub const CATEGORIES: [&str; 8] = [
    "sponsor", "selfpromo", "interaction", "intro", "outro", "preview", "filler", "music_offtopic",
];

/// Settings of the cut with fades (Settings, SponsorBlock card).
#[derive(Clone, Debug)]
pub struct FadeSettings {
    /// fade out before the card (start of the removed part), seconds
    pub fade_before: f64,
    /// duration of the black card with the caption, seconds
    pub card: f64,
    /// fade in after the card (end of the removed part), seconds
    pub fade_after: f64,
    /// the card text (in the app language, provided by the UI)
    pub text: String,
}

impl Default for FadeSettings {
    fn default() -> Self {
        FadeSettings { fade_before: 1.0, card: 2.0, fade_after: 1.0, text: "Kivágott tartalom".into() }
    }
}

/// The video's SponsorBlock segments: (category, start, end). Only the start of the hashed video id
/// is sent (like yt-dlp does); empty list on error.
pub fn fetch_segments(video_id: &str) -> Vec<(String, f64, f64)> {
    use sha2::{Digest, Sha256};
    let hash = Sha256::digest(video_id.as_bytes());
    let prefix: String = hash.iter().take(2).map(|b| format!("{b:02x}")).collect();
    let cats = serde_json::to_string(&CATEGORIES).unwrap_or_default();
    let url = format!("{API}/api/skipSegments/{prefix}?service=YouTube&categories={}", urlencode(&cats));
    let Ok(mut resp) = ureq::get(&url).call() else { return Vec::new() };
    let Ok(text) = resp.body_mut().read_to_string() else { return Vec::new() };
    let data: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
    let mut out = Vec::new();
    for video in data.as_array().map(Vec::as_slice).unwrap_or(&[]) {
        if video.get("videoID").and_then(Value::as_str) != Some(video_id) {
            continue;
        }
        for seg in video.get("segments").and_then(Value::as_array).map(Vec::as_slice).unwrap_or(&[]) {
            let cat = seg.get("category").and_then(Value::as_str).unwrap_or("");
            let action = seg.get("actionType").and_then(Value::as_str).unwrap_or("skip");
            let range = seg.get("segment").and_then(Value::as_array);
            let (Some(s), Some(e)) = (range.and_then(|r| r.first()?.as_f64()), range.and_then(|r| r.get(1)?.as_f64())) else {
                continue;
            };
            if CATEGORIES.contains(&cat) && e > s && action == "skip" {
                out.push((cat.to_string(), s, e));
            }
        }
    }
    out
}

fn urlencode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Non-overlapping (start, end, category) list from the segments to remove.
pub fn merge_cut_ranges(segments: &[(String, f64, f64)], duration: Option<f64>) -> Vec<(f64, f64, String)> {
    let mut ranges: Vec<(f64, f64, String)> = segments
        .iter()
        .filter_map(|(cat, s, e)| {
            let start = s.max(0.0);
            let end = duration.map_or(*e, |d| e.min(d));
            (end - start >= 0.2).then(|| (start, end, cat.clone()))
        })
        .collect();
    ranges.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mut merged: Vec<(f64, f64, String)> = Vec::new();
    for (start, end, cat) in ranges {
        match merged.last_mut() {
            Some(last) if start <= last.1 + 0.5 => last.1 = last.1.max(end),
            _ => merged.push((start, end, cat)),
        }
    }
    merged
}

#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// a kept part on the old timeline
    Clip(f64, f64),
    /// fade out: start of the removed part
    Out(f64, f64),
    /// black card with the caption
    Card,
    /// fade in: end of the removed part
    In(f64, f64),
}

/// The pieces in order, and the time map: [(old start, old end, new start)] for the kept parts
/// (used to move the chapters), plus the new total length.
pub fn build_fade_plan(duration: f64, cuts: &[(f64, f64, String)], fs: &FadeSettings) -> (Vec<Piece>, Vec<(f64, f64, f64)>, f64) {
    let (mut plan, mut kept) = (Vec::new(), Vec::new());
    let mut pos = 0.0; // on the old timeline
    let mut new = 0.0; // on the new timeline
    for (start, end, _) in cuts {
        if start - pos >= 0.05 {
            plan.push(Piece::Clip(pos, *start));
            kept.push((pos, *start, new));
            new += start - pos;
        }
        let half = (end - start) / 2.0;
        let f_out = fs.fade_before.min(half);
        if *start > 0.05 && f_out >= 0.1 {
            plan.push(Piece::Out(*start, start + f_out));
            new += f_out;
        }
        if fs.card >= 0.1 {
            plan.push(Piece::Card);
            new += fs.card;
        }
        let f_in = fs.fade_after.min(half);
        if *end < duration - 0.05 && f_in >= 0.1 {
            plan.push(Piece::In(end - f_in, *end));
            new += f_in;
        }
        pos = *end;
    }
    if duration - pos >= 0.05 {
        plan.push(Piece::Clip(pos, duration));
        kept.push((pos, duration, new));
        new += duration - pos;
    }
    (plan, kept, new)
}

/// The original chapters on the new timeline. A chapter start inside a removed part moves to the
/// start of the next kept part.
pub fn remap_chapters(chapters: &[(f64, f64, String)], kept: &[(f64, f64, f64)], total: f64) -> Vec<(f64, f64, String)> {
    let to_new = |sec: f64| {
        for (a, b, off) in kept {
            if sec < *a {
                return *off;
            }
            if sec <= *b {
                return off + sec - a;
            }
        }
        total
    };
    chapters
        .iter()
        .filter(|(_, _, title)| !title.starts_with("[SponsorBlock]"))
        .map(|(s, e, title)| (to_new(*s), to_new(*e), title.clone()))
        .filter(|(s, e, _)| e - s >= 1.0)
        .collect()
}

// ---------- file data (ffprobe) ----------

#[derive(Debug, Default)]
pub struct Probe {
    /// the container name(s) by ffprobe (e.g. "mov,mp4,m4a,3gp,3g2,mj2", "image2" for an image)
    pub format_name: String,
    pub duration: f64,
    pub bit_rate: i64,
    /// (width, height, frame rate, pixel format, bitrate) – the cover image does not count
    pub video: Option<(u32, u32, f64, String, i64)>,
    /// audio sample rate
    pub audio: Option<u32>,
    /// video and audio codec (e.g. "h264", "aac"), number of audio channels, and the video's
    /// transfer curve ("smpte2084" or "arib-std-b67" for HDR)
    pub vcodec: String,
    pub acodec: String,
    pub channels: u32,
    pub transfer: String,
    /// index of the embedded cover image among the file's streams
    pub cover: Option<usize>,
    pub tags: Vec<(String, String)>,
    pub chapters: Vec<(f64, f64, String)>,
}

pub fn probe(path: &Path) -> Option<Probe> {
    let ffprobe = tools::find("ffprobe")?;
    let mut cmd = quiet_command(&ffprobe.to_string_lossy());
    cmd.args(["-v", "error", "-print_format", "json", "-show_streams", "-show_format", "-show_chapters"]).arg(path);
    let out = crate::system::output_with_timeout(&mut cmd, crate::system::PROBE_LIMIT)?;
    let d: Value = serde_json::from_slice(&out).ok()?;
    let num = |v: &Value| v.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| v.as_f64());
    let fmt = &d["format"];
    let mut p = Probe {
        format_name: fmt["format_name"].as_str().unwrap_or("").to_string(),
        duration: num(&fmt["duration"]).unwrap_or(0.0),
        bit_rate: num(&fmt["bit_rate"]).unwrap_or(0.0) as i64,
        ..Default::default()
    };
    if let Some(tags) = fmt["tags"].as_object() {
        p.tags = tags.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
    }
    for (i, st) in d["streams"].as_array().map(Vec::as_slice).unwrap_or(&[]).iter().enumerate() {
        let kind = st["codec_type"].as_str().unwrap_or("");
        if kind == "video" {
            if st["disposition"]["attached_pic"].as_i64() == Some(1) {
                p.cover.get_or_insert(i);
                continue;
            }
            if p.video.is_some() || st["width"].as_u64().is_none() {
                continue;
            }
            let rate = st["avg_frame_rate"].as_str().filter(|r| *r != "0/0").or(st["r_frame_rate"].as_str()).unwrap_or("30/1");
            let fps = rate
                .split_once('/')
                .and_then(|(n, d)| Some(n.parse::<f64>().ok()? / d.parse::<f64>().ok().filter(|d| *d != 0.0)?))
                .filter(|f| (1.0..=240.0).contains(f))
                .unwrap_or(30.0);
            p.vcodec = st["codec_name"].as_str().unwrap_or("").to_string();
            p.transfer = st["color_transfer"].as_str().unwrap_or("").to_string();
            p.video = Some((
                st["width"].as_u64()? as u32,
                st["height"].as_u64()? as u32,
                fps,
                st["pix_fmt"].as_str().unwrap_or("").to_string(),
                num(&st["bit_rate"]).unwrap_or(0.0) as i64,
            ));
        } else if kind == "audio" && p.audio.is_none() {
            p.audio = Some(num(&st["sample_rate"]).unwrap_or(48000.0) as u32);
            p.acodec = st["codec_name"].as_str().unwrap_or("").to_string();
            p.channels = st["channels"].as_u64().unwrap_or(2) as u32;
        }
    }
    for ch in d["chapters"].as_array().map(Vec::as_slice).unwrap_or(&[]) {
        let title = ch["tags"]["title"].as_str().unwrap_or("").to_string();
        if let (Some(s), Some(e)) = (num(&ch["start_time"]), num(&ch["end_time"])) {
            p.chapters.push((s, e, title));
        }
    }
    Some(p)
}

// ---------- the caption card ----------

const CARD_FONTS: [&str; 8] = [
    "/System/Library/Fonts/Helvetica.ttc",
    "/System/Library/Fonts/SFNS.ttf",
    "/Library/Fonts/Arial.ttf",
    "C:/Windows/Fonts/segoeui.ttf",
    "C:/Windows/Fonts/arial.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/TTF/DejaVuSans.ttf",
    "/usr/share/fonts/dejavu/DejaVuSans.ttf",
];

/// A black image with white text in the middle (drawn as an image, so ffmpeg's fonts are not
/// needed). If no font is found, a plain black image.
pub fn make_card(path: &Path, width: u32, height: u32, text: &str) -> Result<(), String> {
    use ab_glyph::{FontVec, PxScale};
    let mut img = image::RgbImage::from_pixel(width, height, image::Rgb([0, 0, 0]));
    let font = CARD_FONTS.iter().find_map(|p| {
        let data = std::fs::read(p).ok()?;
        FontVec::try_from_vec_and_index(data, 0).ok()
    });
    if let (Some(font), false) = (font, text.trim().is_empty()) {
        // the font size follows the image height and shrinks if the text would not fit
        let mut size = (height as f32 / 20.0).max(14.0);
        let mut w;
        loop {
            w = imageproc::drawing::text_size(PxScale::from(size), &font, text).0;
            if w as f32 <= width as f32 * 0.9 || size <= 10.0 {
                break;
            }
            size *= 0.9;
        }
        let scale = PxScale::from(size);
        let (tw, th) = imageproc::drawing::text_size(scale, &font, text);
        let x = (width as i32 - tw as i32) / 2;
        let y = (height as i32 - th as i32) / 2;
        imageproc::drawing::draw_text_mut(&mut img, image::Rgb([235, 235, 235]), x, y, scale, &font, text);
    }
    img.save(path).map_err(|e| e.to_string())
}

// ---------- ffmpeg ----------

/// ffmpeg's metadata file: the file's tags (title, artist ...) and the chapters.
pub(crate) fn ffmetadata(tags: &[(String, String)], chapters: &[(f64, f64, String)]) -> String {
    let esc = |s: &str| {
        s.chars()
            .filter(|c| *c != '\r')
            .flat_map(|c| match c {
                '=' | ';' | '#' | '\\' | '\n' => vec!['\\', c],
                _ => vec![c],
            })
            .collect::<String>()
    };
    let mut out = String::from(";FFMETADATA1\n");
    for (k, v) in tags {
        // ffmpeg writes the encoder and format tags itself
        if ["encoder", "major_brand", "minor_version", "compatible_brands"].contains(&k.to_lowercase().as_str()) {
            continue;
        }
        out += &format!("{}={}\n", esc(k), esc(v));
    }
    for (s, e, title) in chapters {
        out += &format!("[CHAPTER]\nTIMEBASE=1/1000\nSTART={}\nEND={}\ntitle={}\n", (s * 1000.0) as i64, (e * 1000.0) as i64, esc(title));
    }
    out
}

/// Run ffmpeg with progress (-progress pipe:1). Can be cancelled with `key` (Running).
pub(crate) fn run_ffmpeg(args: &[String], running: &Running, key: &str, total: f64, progress: &dyn Fn(f64)) -> Result<(), String> {
    let ffmpeg = tools::find("ffmpeg").ok_or("ffmpeg")?;
    let mut cmd = quiet_command(&ffmpeg.to_string_lossy());
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    tools::own_group(&mut cmd);
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    let cancelled = running.add(key, child.id());
    let mut err = child.stderr.take().unwrap();
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    for line in crate::system::lossy_lines(child.stdout.take().unwrap()) {
        if let Some(us) = line.strip_prefix("out_time_us=").and_then(|v| v.trim().parse::<i64>().ok()) {
            progress((us as f64 / 1e6 / total.max(0.1) * 100.0).clamp(0.0, 99.0));
        }
    }
    let status = child.wait();
    let errors = err_thread.join().unwrap_or_default();
    running.remove(key);
    if cancelled.load(Ordering::SeqCst) {
        return Err("cancelled".into());
    }
    if status.map(|s| s.success()).unwrap_or(false) {
        Ok(())
    } else {
        let tail: Vec<&str> = errors.lines().rev().take(5).collect();
        Err(format!("ffmpeg: {}", tail.into_iter().rev().collect::<Vec<_>>().join(" ")))
    }
}

fn work_dir() -> Result<PathBuf, String> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let dir = std::env::temp_dir().join(format!("vr-fade-{}-{stamp}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let ext = path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    path.with_file_name(format!("{stem}.{suffix}.{ext}"))
}

/// Options for putting the cover back and for the output format.
fn cover_and_container_args(a: &mut Vec<String>, path: &Path, cover_input: Option<(usize, usize)>, has_video: bool) {
    let is_mp3 = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3"));
    if let Some((input, stream)) = cover_input {
        let v = if has_video { 1 } else { 0 };
        a.extend(["-map".into(), format!("{input}:{stream}"), format!("-c:v:{v}"), "copy".into(), format!("-disposition:v:{v}"), "attached_pic".into()]);
    }
    if is_mp3 {
        a.extend(["-id3v2_version".into(), "3".into()]);
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if ["mp4", "m4a", "mov"].contains(&ext.as_str()) {
        a.extend(["-movflags".into(), "+faststart".into()]);
    }
}

/// Re-encode the file with the cuts and fades. Err for HDR, without an encoder or on failure (then
/// the plain cut follows).
pub fn fade_cut(path: &Path, cuts: &[(f64, f64, String)], fs: &FadeSettings, kbps: Option<u32>, running: &Running, key: &str, progress: &dyn Fn(f64)) -> Result<(), String> {
    let media = probe(path).filter(|m| m.duration > 0.0).ok_or("ffprobe")?;
    if let Some((_, _, _, pix, _)) = &media.video
        && (pix.contains("10") || pix.contains("12")) {
            return Err("HDR".into()); // with HDR the colors of the black-and-white card would be wrong
        }
    let encs = crate::ytdlp::ffmpeg_encoders();
    let vcodec: Vec<String> = match &media.video {
        None => Vec::new(),
        Some((_, _, _, _, vrate)) => {
            if cfg!(target_os = "macos") && encs.contains("h264_videotoolbox") {
                let rate = if *vrate > 0 { *vrate } else { (media.bit_rate - 160_000).max(0) };
                let rate = if rate > 0 { ((rate as f64 * 1.4) as i64).max(2_000_000) } else { 8_000_000 };
                ["-c:v:0", "h264_videotoolbox", "-b:v:0", &rate.to_string(), "-allow_sw", "1"].map(String::from).to_vec()
            } else if encs.contains("libx264") {
                ["-c:v:0", "libx264", "-preset", "veryfast", "-crf", "18"].map(String::from).to_vec()
            } else {
                return Err("no h264 encoder".into());
            }
        }
    };
    let is_mp3 = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("mp3"));
    let acodec: Vec<String> = if is_mp3 {
        vec!["-c:a".into(), "libmp3lame".into(), "-b:a".into(), format!("{}k", kbps.unwrap_or(192))]
    } else {
        ["-c:a", "aac", "-b:a", "192k"].map(String::from).to_vec()
    };
    let (plan, kept, total) = build_fade_plan(media.duration, cuts, fs);
    let work = work_dir()?;
    let result = (|| -> Result<(), String> {
        let src = path.to_string_lossy().into_owned();
        let mut args: Vec<String> = ["-hide_banner", "-nostdin", "-y"].map(String::from).to_vec();
        let mut filters: Vec<String> = Vec::new();
        let mut n = 0usize;
        let mut pads = 0usize;
        let sr = media.audio.unwrap_or(48000);
        let anorm = format!("aformat=sample_rates={sr}:channel_layouts=stereo");
        let (vnorm, w, h, fps) = match &media.video {
            Some((w, h, fps, _, _)) => {
                let (w, h) = (w + w % 2, h + h % 2);
                (format!("fps={fps:.5},scale={w}:{h},setsar=1,format=yuv420p"), w, h, *fps)
            }
            None => (String::new(), 0, 0, 30.0),
        };
        let card_png = work.join("card.png");
        if media.video.is_some() && plan.contains(&Piece::Card) {
            make_card(&card_png, w, h, &fs.text)?;
        }
        for piece in &plan {
            match piece {
                Piece::Card => {
                    let len = fs.card;
                    if media.video.is_some() {
                        let f = (len / 4.0).min(0.2);
                        args.extend(["-loop".into(), "1".into(), "-framerate".into(), format!("{fps:.5}"), "-t".into(), format!("{len}"), "-i".into(), card_png.to_string_lossy().into_owned()]);
                        filters.push(format!("[{n}:v]{vnorm},fade=t=in:d={f},fade=t=out:st={}:d={f}[v{pads}]", len - f));
                        n += 1;
                    }
                    args.extend(["-f".into(), "lavfi".into(), "-t".into(), format!("{len}"), "-i".into(), format!("anullsrc=r={sr}:cl=stereo")]);
                    filters.push(format!("[{n}:a]{anorm}[a{pads}]"));
                    n += 1;
                }
                Piece::Clip(a, b) | Piece::Out(a, b) | Piece::In(a, b) => {
                    let len = b - a;
                    args.extend(["-ss".into(), format!("{a:.3}"), "-t".into(), format!("{len:.3}"), "-i".into(), src.clone()]);
                    let (vf, af) = match piece {
                        Piece::Out(..) => (format!(",fade=t=out:st=0:d={len:.3}"), format!(",afade=t=out:st=0:d={len:.3}")),
                        Piece::In(..) => (format!(",fade=t=in:st=0:d={len:.3}"), format!(",afade=t=in:st=0:d={len:.3}")),
                        _ => (String::new(), String::new()),
                    };
                    if media.video.is_some() {
                        filters.push(format!("[{n}:v:0]setpts=PTS-STARTPTS,{vnorm}{vf}[v{pads}]"));
                    }
                    if media.audio.is_some() {
                        filters.push(format!("[{n}:a:0]asetpts=PTS-STARTPTS,{anorm}{af}[a{pads}]"));
                    } else {
                        filters.push(format!("anullsrc=r={sr}:cl=stereo,atrim=0:{len:.3}[a{pads}]"));
                    }
                    n += 1;
                }
            }
            pads += 1;
        }
        let has_v = media.video.is_some();
        let streams: String = (0..pads).map(|i| format!("{}[a{i}]", if has_v { format!("[v{i}]") } else { String::new() })).collect();
        filters.push(format!("{streams}concat=n={pads}:v={}:a=1{}[aout]", u8::from(has_v), if has_v { "[vout]" } else { "" }));
        let graph = filters.join(";");
        // file tags and the moved chapters
        let meta = work.join("meta.txt");
        std::fs::write(&meta, ffmetadata(&media.tags, &remap_chapters(&media.chapters, &kept, total))).map_err(|e| e.to_string())?;
        args.extend(["-f".into(), "ffmetadata".into(), "-i".into(), meta.to_string_lossy().into_owned()]);
        let meta_input = n;
        n += 1;
        let cover_input = media.cover.map(|idx| {
            args.extend(["-i".into(), src.clone()]);
            (n, idx)
        });
        if graph.len() < 20000 {
            args.extend(["-filter_complex".into(), graph]);
        } else {
            // with very many cuts the graph goes in a file (the Windows command line length is
            // limited), ffmpeg 7+
            let script = work.join("filter.txt");
            std::fs::write(&script, graph).map_err(|e| e.to_string())?;
            args.extend(["-/filter_complex".into(), script.to_string_lossy().into_owned()]);
        }
        if has_v {
            args.extend(["-map".into(), "[vout]".into()]);
            args.extend(vcodec.clone());
        }
        args.extend(["-map".into(), "[aout]".into()]);
        args.extend(acodec.clone());
        args.extend(["-map_metadata".into(), meta_input.to_string(), "-map_chapters".into(), meta_input.to_string()]);
        cover_and_container_args(&mut args, path, cover_input, has_v);
        let out = with_suffix(path, "fade");
        args.extend(["-progress".into(), "pipe:1".into(), "-nostats".into(), "-loglevel".into(), "error".into(), out.to_string_lossy().into_owned()]);
        let r = run_ffmpeg(&args, running, key, total, progress);
        if r.is_err() || !out.is_file() {
            let _ = std::fs::remove_file(&out);
            return r.and(Err("ffmpeg".into()));
        }
        std::fs::rename(&out, path).map_err(|e| e.to_string())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// Plain cut without re-encoding (at the nearest keyframe), the fallback for the fades.
pub fn plain_cut(path: &Path, cuts: &[(f64, f64, String)], running: &Running, key: &str) -> Result<(), String> {
    let media = probe(path).filter(|m| m.duration > 0.0).ok_or("ffprobe")?;
    let none = FadeSettings { fade_before: 0.0, card: 0.0, fade_after: 0.0, text: String::new() };
    let (_, kept, total) = build_fade_plan(media.duration, cuts, &none);
    let work = work_dir()?;
    let result = (|| -> Result<(), String> {
        let src = path.to_string_lossy().replace('\'', "'\\''");
        let mut list = String::from("ffconcat version 1.0\n");
        for (a, b, _) in &kept {
            list += &format!("file '{src}'\ninpoint {a:.3}\noutpoint {b:.3}\n");
        }
        let list_file = work.join("list.txt");
        std::fs::write(&list_file, list).map_err(|e| e.to_string())?;
        let meta = work.join("meta.txt");
        std::fs::write(&meta, ffmetadata(&media.tags, &remap_chapters(&media.chapters, &kept, total))).map_err(|e| e.to_string())?;
        let mut args: Vec<String> = ["-hide_banner", "-nostdin", "-y", "-f", "concat", "-safe", "0", "-i"].map(String::from).to_vec();
        args.push(list_file.to_string_lossy().into_owned());
        args.extend(["-f".into(), "ffmetadata".into(), "-i".into(), meta.to_string_lossy().into_owned()]);
        let cover_input = media.cover.map(|idx| {
            args.extend(["-i".into(), path.to_string_lossy().into_owned()]);
            (2, idx)
        });
        let has_v = media.video.is_some();
        args.extend(["-map", "0:V?", "-map", "0:a?", "-c", "copy", "-map_metadata", "1", "-map_chapters", "1"].map(String::from));
        cover_and_container_args(&mut args, path, cover_input, has_v);
        let out = with_suffix(path, "cut");
        args.extend(["-progress".into(), "pipe:1".into(), "-nostats".into(), "-loglevel".into(), "error".into(), out.to_string_lossy().into_owned()]);
        let r = run_ffmpeg(&args, running, key, total, &|_| {});
        if r.is_err() || !out.is_file() {
            let _ = std::fs::remove_file(&out);
            return r.and(Err("ffmpeg".into()));
        }
        std::fs::rename(&out, path).map_err(|e| e.to_string())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metaadat_kodolas() {
        let m = ffmetadata(&[("title".into(), "a=b;c\r\nd".into())], &[(0.0, 1.5, "x#y".into())]);
        assert!(m.contains("title=a\\=b\\;c\\\nd\n"), "{m}");
        assert!(m.contains("title=x\\#y\n") && !m.contains('\r'));
    }

    #[test]
    fn reszek_osszevonasa() {
        // Python test: test_merge_cut_ranges
        let segs = vec![
            ("sponsor".to_string(), 10.0, 20.0),
            ("intro".to_string(), 20.3, 25.0),
            ("sponsor".to_string(), 50.0, 50.1),
            ("outro".to_string(), 90.0, 200.0),
        ];
        assert_eq!(merge_cut_ranges(&segs, Some(100.0)), vec![(10.0, 25.0, "sponsor".into()), (90.0, 100.0, "outro".into())]);
    }

    #[test]
    fn attunes_terv() {
        // Python test: test_build_fade_plan (here the card is 2 s by default)
        let fs = FadeSettings::default();
        let (plan, kept, total) = build_fade_plan(60.0, &[(10.0, 20.0, "sponsor".into())], &fs);
        assert_eq!(plan, vec![Piece::Clip(0.0, 10.0), Piece::Out(10.0, 11.0), Piece::Card, Piece::In(19.0, 20.0), Piece::Clip(20.0, 60.0)]);
        assert_eq!(kept[0], (0.0, 10.0, 0.0));
        assert_eq!(kept[1].2, 10.0 + 1.0 + 2.0 + 1.0);
        assert_eq!(total, 54.0);
        // without fades and card: the plan of a plain cut
        let none = FadeSettings { fade_before: 0.0, card: 0.0, fade_after: 0.0, text: String::new() };
        let (plan, _, total) = build_fade_plan(60.0, &[(10.0, 20.0, "sponsor".into())], &none);
        assert_eq!(plan, vec![Piece::Clip(0.0, 10.0), Piece::Clip(20.0, 60.0)]);
        assert_eq!(total, 50.0);
    }

    #[test]
    fn fejezetek_atszamolasa() {
        let kept = vec![(0.0, 10.0, 0.0), (20.0, 60.0, 14.0)];
        let ch = vec![(0.0, 15.0, "Eleje".to_string()), (15.0, 60.0, "Vége".to_string()), (12.0, 12.5, "[SponsorBlock]: x".to_string())];
        assert_eq!(remap_chapters(&ch, &kept, 54.0), vec![(0.0, 14.0, "Eleje".into()), (14.0, 54.0, "Vége".into())]);
    }

    /// Cut with fades and plain cut on a real (downloaded) file, with cover and tags: cargo test
    /// vagas_valodi -- --ignored --nocapture
    #[test]
    #[ignore]
    fn vagas_valodi() {
        use crate::ytdlp::{JobEvent, JobSpec, run_job};
        tools::use_debug_tools();
        let running = Running::default();
        let dir = tempfile::tempdir().unwrap();
        for audio in [false, true] {
            let job = JobSpec {
                id: format!("v{audio}"), url: "https://www.youtube.com/watch?v=jNQXAC9IVRw".into(),
                folder: dir.path().to_string_lossy().into(), basename: "zoo".into(), audio, kbps: 128,
                height: Some(240), cookie_browser: "Nincs".into(), temp_local: true, embed_meta: true,
                ..Default::default()
            };
            let last = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
            let l2 = last.clone();
            let ch: tauri::ipc::Channel<JobEvent> = tauri::ipc::Channel::new(move |b| {
                if let tauri::ipc::InvokeResponseBody::Json(j) = b { *l2.lock().unwrap() = j }
                Ok(())
            });
            run_job(&running, job, ch, &|b: &str| b.to_string());
            println!("letöltés: {}", last.lock().unwrap());
        }
        let cuts = vec![(5.0, 9.0, "sponsor".to_string())];
        for ext in ["mp4", "mp3"] {
            let src = dir.path().join(format!("zoo.{ext}"));
            let before = probe(&src).unwrap();
            let fade = dir.path().join(format!("fade.{ext}"));
            let plain = dir.path().join(format!("plain.{ext}"));
            std::fs::copy(&src, &fade).unwrap();
            std::fs::copy(&src, &plain).unwrap();
            let r1 = fade_cut(&fade, &cuts, &FadeSettings::default(), Some(128), &running, "f", &|_| {});
            let r2 = plain_cut(&plain, &cuts, &running, "p");
            let (a, b) = (probe(&fade).unwrap(), probe(&plain).unwrap());
            let title = |p: &Probe| p.tags.iter().find(|(k, _)| k.eq_ignore_ascii_case("title")).map(|(_, v)| v.clone());
            println!("{ext}: eredeti {:.2} mp borító:{:?} cím:{:?}", before.duration, before.cover, title(&before));
            println!("  áttűnés {r1:?}: {:.2} mp borító:{:?} cím:{:?}", a.duration, a.cover, title(&a));
            println!("  sima    {r2:?}: {:.2} mp borító:{:?} cím:{:?}", b.duration, b.cover, title(&b));
            assert!(r1.is_ok() && r2.is_ok());
        }
    }

    #[test]
    fn kartya_kep() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("k.png");
        make_card(&p, 640, 360, "Kivágott tartalom – nagyon hosszú felirat, ami nem fér el egy sorban").unwrap();
        let img = image::open(&p).unwrap().to_rgb8();
        assert_eq!(img.dimensions(), (640, 360));
        let bright = img.pixels().filter(|px| px.0[0] > 128).count();
        println!("világos képpontok: {bright}");
        if let Ok(dir) = std::env::var("VR_CARD_OUT") {
            make_card(&Path::new(&dir).join("kartya.png"), 1280, 720, "Kivágott tartalom").unwrap();
        }
    }
}
