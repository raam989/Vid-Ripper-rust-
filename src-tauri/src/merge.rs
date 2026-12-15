//! Merging videos into one file.
//!
//! If the videos are alike (codec, resolution, frame rate, audio) and there is no transition,
//! ffmpeg's concat demuxer joins them without re-encoding and without quality loss ("fast merge").
//! Otherwise they are re-encoded: every video is scaled to the common size (with black bars),
//! videos without audio get silence, and an optional fade to black goes between the videos. In the
//! merged file every original video is a chapter with its title.
//!
//! HDR: only identical HDR videos can be merged, fast (without re-encoding). Mixed HDR and SDR
//! videos, or HDR that would need re-encoding, are not allowed. Audio can only be merged with
//! audio; the merged audio file is mp3.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::paths::log_error;
use crate::sponsor::{Probe, ffmetadata, probe, run_ffmpeg};
use crate::ytdlp::{Running, ffmpeg_encoders, make_job_temp};

/// An input's data for the UI (the merge dialog shows the duration and size from it).
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct InputInfo {
    pub path: String,
    pub duration: f64,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub has_video: bool,
    pub has_audio: bool,
    pub hdr: bool,
    pub vcodec: String,
    pub acodec: String,
    pub pix_fmt: String,
    pub sample_rate: u32,
    pub channels: u32,
    /// video bitrate (0: unknown), for the re-encoding bitrate
    pub bit_rate: i64,
}

fn info_from(path: &str, p: &Probe) -> InputInfo {
    let (width, height, fps, pix_fmt, vrate) = p.video.clone().unwrap_or_default();
    InputInfo {
        path: path.to_string(),
        duration: p.duration,
        width,
        height,
        fps,
        has_video: p.video.is_some(),
        has_audio: p.audio.is_some(),
        hdr: p.video.is_some() && (p.transfer == "smpte2084" || p.transfer == "arib-std-b67"),
        vcodec: p.vcodec.clone(),
        acodec: p.acodec.clone(),
        pix_fmt,
        sample_rate: p.audio.unwrap_or(0),
        channels: p.channels,
        bit_rate: if vrate > 0 { vrate } else { p.bit_rate },
    }
}

/// A file's data (ffprobe), or None if it is not video or audio.
pub fn input_info(path: &str) -> Option<InputInfo> {
    let p = probe(Path::new(path)).filter(crate::history::is_media)?;
    Some(info_from(path, &p))
}

/// What the merge will be: fast (without re-encoding) or re-encoding, the output format and size.
/// `error`: why it cannot be merged (the UI explains it).
#[derive(Serialize, Debug, PartialEq, Default)]
pub struct Plan {
    pub copy: bool,
    pub ext: String,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    /// every video has the same size (then the resolution row is not needed)
    pub same_size: bool,
    pub audio_only: bool,
    pub duration: f64,
    /// "few" (fewer than two files), "mixed_audio" (audio and video mixed), "mixed_hdr" (HDR and
    /// SDR mixed), "hdr_encode" (HDR, but re-encoding would be needed)
    pub error: Option<String>,
    /// why re-encoding is needed (the UI explains it): "fade", "scale" (the chosen size differs),
    /// "size:1920x1080,1280x720", "fps:25,50", "vcodec:h264,vp9", "pix_fmt:…", "audio:aac 44100
    /// Hz,opus 48000 Hz", "audio_missing" (one has no audio)
    pub reasons: Vec<String>,
}

/// The differing values in order of first appearance; None if all are the same.
fn differing(values: impl Iterator<Item = String>) -> Option<String> {
    let mut seen: Vec<String> = Vec::new();
    for v in values {
        if !seen.contains(&v) {
            seen.push(v);
        }
    }
    (seen.len() > 1).then(|| seen.join(","))
}

fn audio_label(i: &InputInfo) -> String {
    let ch = match i.channels {
        1 => " mono".to_string(),
        2 | 0 => String::new(),
        n => format!(" {n}ch"),
    };
    format!("{} {} Hz{ch}", i.acodec, i.sample_rate)
}

/// The reasons for re-encoding (only if the merge is not fast).
fn reasons(inputs: &[&InputInfo], fade: bool, size_kept: bool) -> Vec<String> {
    let mut r = Vec::new();
    if fade {
        r.push("fade".to_string());
    }
    let video = inputs.iter().all(|i| i.has_video);
    if video {
        if let Some(d) = differing(inputs.iter().map(|v| format!("{}x{}", v.width, v.height))) {
            r.push(format!("size:{d}"));
        } else if !size_kept {
            r.push("scale".to_string());
        }
        if let Some(d) = differing(inputs.iter().map(|v| format!("{}", (v.fps * 100.0).round() / 100.0))) {
            r.push(format!("fps:{d}"));
        }
        if let Some(d) = differing(inputs.iter().map(|v| v.vcodec.clone())) {
            r.push(format!("vcodec:{d}"));
        }
        if let Some(d) = differing(inputs.iter().map(|v| v.pix_fmt.clone())) {
            r.push(format!("pix_fmt:{d}"));
        }
        if inputs.iter().any(|v| v.has_audio) && inputs.iter().any(|v| !v.has_audio) {
            r.push("audio_missing".to_string());
        }
    }
    let with_audio: Vec<&&InputInfo> = inputs.iter().filter(|i| i.has_audio).collect();
    if let Some(d) = differing(with_audio.iter().map(|i| audio_label(i))) {
        r.push(format!("audio:{d}"));
    } else if !video && with_audio.first().is_some_and(|a| a.acodec != "mp3") {
        r.push("audio:".to_string() + &with_audio[0].acodec);
    }
    r
}

/// Even number (encoders want even sizes).
fn even(n: f64) -> u32 {
    let n = n.round().max(2.0) as u32;
    n + n % 2
}

/// The common size: "largest" (the largest video), "first" (the first one), or a height ("1080"),
/// with the aspect ratio of the largest video.
fn target_size(videos: &[&InputInfo], scale: &str) -> (u32, u32) {
    let largest = videos.iter().max_by_key(|v| (v.width as u64) * (v.height as u64)).unwrap();
    match scale {
        "first" => (even(videos[0].width as f64), even(videos[0].height as f64)),
        s => match s.parse::<u32>() {
            Ok(h) if h > 0 => {
                let aspect = largest.width as f64 / largest.height.max(1) as f64;
                (even(h as f64 * aspect), even(h as f64))
            }
            _ => (even(largest.width as f64), even(largest.height as f64)),
        },
    }
}

/// Codecs that can go into mp4 without re-encoding (the others go into mkv).
const MP4_VIDEO: [&str; 4] = ["h264", "hevc", "av1", "vp9"];
const MP4_AUDIO: [&str; 6] = ["aac", "mp3", "opus", "ac3", "eac3", "alac"];

pub fn plan(inputs: &[InputInfo], scale: &str, fade: bool) -> Plan {
    let duration = inputs.iter().map(|i| i.duration).sum();
    let mut p = Plan { duration, ..Default::default() };
    if inputs.len() < 2 {
        p.error = Some("few".into());
        return p;
    }
    let videos: Vec<&InputInfo> = inputs.iter().filter(|i| i.has_video).collect();
    if !videos.is_empty() && videos.len() != inputs.len() {
        p.error = Some("mixed_audio".into());
        return p;
    }
    if videos.is_empty() {
        // audio only: mp3; without re-encoding if all are the same mp3
        let a = &inputs[0];
        p.audio_only = true;
        p.same_size = true;
        p.ext = "mp3".into();
        p.copy = !fade
            && inputs.iter().all(|i| i.acodec == "mp3" && i.sample_rate == a.sample_rate && i.channels == a.channels);
        if !p.copy {
            p.reasons = reasons(&inputs.iter().collect::<Vec<_>>(), fade, true);
        }
        return p;
    }
    let hdr = videos.iter().filter(|v| v.hdr).count();
    if hdr > 0 && hdr < videos.len() {
        p.error = Some("mixed_hdr".into());
        return p;
    }
    let first = videos[0];
    p.same_size = videos.iter().all(|v| v.width == first.width && v.height == first.height);
    let (w, h) = target_size(&videos, scale);
    p.width = w;
    p.height = h;
    p.fps = videos.iter().map(|v| v.fps).fold(0.0, f64::max).clamp(1.0, 60.0);
    let alike = videos.iter().all(|v| {
        v.vcodec == first.vcodec
            && v.width == first.width
            && v.height == first.height
            && (v.fps - first.fps).abs() < 0.01
            && v.pix_fmt == first.pix_fmt
            && v.has_audio == first.has_audio
            && (!v.has_audio || (v.acodec == first.acodec && v.sample_rate == first.sample_rate && v.channels == first.channels))
    });
    // the chosen size forces re-encoding only if it differs from the videos' size
    let size_kept = w == even(first.width as f64) && h == even(first.height as f64);
    p.copy = !fade && alike && size_kept;
    if !p.copy {
        p.reasons = reasons(&videos, fade, size_kept);
    }
    if hdr > 0 && !p.copy {
        p.error = Some("hdr_encode".into());
        return p;
    }
    p.ext = if !p.copy {
        "mp4".into()
    } else if hdr > 0 || !MP4_VIDEO.contains(&first.vcodec.as_str()) || (first.has_audio && !MP4_AUDIO.contains(&first.acodec.as_str())) {
        "mkv".into()
    } else {
        "mp4".into()
    };
    p
}

/// Chapters: every input is a chapter with its title, from the real durations.
pub fn chapters(inputs: &[InputInfo], titles: &[String]) -> Vec<(f64, f64, String)> {
    let mut start = 0.0;
    inputs
        .iter()
        .zip(titles)
        .map(|(i, t)| {
            let ch = (start, start + i.duration, t.clone());
            start += i.duration;
            ch
        })
        .collect()
}

/// Length of the fade: at most a third of the video (so they do not overlap in a short video).
fn fade_len(fade: f64, duration: f64) -> f64 {
    fade.min(duration / 3.0).max(0.0)
}

/// The filter graph for re-encoding. The videos are scaled to the common size (proportionally, with
/// black bars) and a common frame rate; audio is 48 kHz stereo, fitted to the video's length
/// (silence for a video without audio). With fades: at the end of the first video, the start of the
/// last, and both ends of the ones in between.
pub fn filter_graph(inputs: &[InputInfo], plan: &Plan, fade: f64) -> String {
    let n = inputs.len();
    let mut parts: Vec<String> = Vec::new();
    let mut pads = String::new();
    let sr = if plan.audio_only { 44100 } else { 48000 };
    for (i, inp) in inputs.iter().enumerate() {
        let d = inp.duration;
        let f = fade_len(fade, d);
        let fade_in = fade > 0.0 && i > 0;
        let fade_out = fade > 0.0 && i + 1 < n;
        if !plan.audio_only {
            let (w, h) = (plan.width, plan.height);
            let mut v = format!(
                "[{i}:V:0]setpts=PTS-STARTPTS,scale={w}:{h}:force_original_aspect_ratio=decrease,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2,setsar=1,fps={:.5},format=yuv420p",
                plan.fps
            );
            if fade_in {
                v += &format!(",fade=t=in:st=0:d={f:.3}");
            }
            if fade_out {
                v += &format!(",fade=t=out:st={:.3}:d={f:.3}", d - f);
            }
            parts.push(format!("{v}[v{i}]"));
            pads += &format!("[v{i}]");
        }
        let anorm = format!("aformat=sample_fmts=fltp:sample_rates={sr}:channel_layouts=stereo");
        let mut a = if inp.has_audio {
            format!("[{i}:a:0]asetpts=PTS-STARTPTS,aresample={sr},{anorm},apad,atrim=0:{d:.3}")
        } else {
            format!("anullsrc=r={sr}:cl=stereo,atrim=0:{d:.3},{anorm}")
        };
        if fade_in {
            a += &format!(",afade=t=in:st=0:d={f:.3}");
        }
        if fade_out {
            a += &format!(",afade=t=out:st={:.3}:d={f:.3}", d - f);
        }
        parts.push(format!("{a}[a{i}]"));
        pads += &format!("[a{i}]");
    }
    if plan.audio_only {
        parts.push(format!("{pads}concat=n={n}:v=0:a=1[aout]"));
    } else {
        parts.push(format!("{pads}concat=n={n}:v=1:a=1[vout][aout]"));
    }
    parts.join(";")
}

/// The concat demuxer list (fast merge). An apostrophe in a file name is written as '\''.
pub fn concat_list(paths: &[&str]) -> String {
    let mut out = String::from("ffconcat version 1.0\n");
    for p in paths {
        out += &format!("file '{}'\n", p.replace('\'', "'\\''"));
    }
    out
}

/// The output name: without characters not allowed in file names, at most 150 characters. If that
/// leaves it empty, the `fallback` (sent by the UI, in the app's language), as a last resort
/// "merged".
pub fn clean_output_name(name: &str, fallback: &str) -> String {
    let clean = |name: &str| {
        let bad = |c: char| r#"\/:*?"<>|"#.contains(c) || c.is_control();
        let s: String = name.chars().filter(|c| !bad(*c)).take(150).collect();
        s.trim().trim_matches('.').trim().to_string()
    };
    [clean(name), clean(fallback)].into_iter().find(|s| !s.is_empty()).unwrap_or_else(|| "merged".into())
}

/// The merge data from the UI.
#[derive(Deserialize, Debug, Clone)]
pub struct MergeSpec {
    pub id: String,
    pub paths: Vec<String>,
    /// chapter titles (one per input)
    pub titles: Vec<String>,
    pub scale: String,
    /// length of the fade in seconds (0: no transition)
    pub fade: f64,
    pub folder: String,
    /// output name without extension
    pub name: String,
    /// name to use if `name` is empty without the forbidden characters (sent by the UI, in the
    /// app's language)
    #[serde(default)]
    pub fallback_name: String,
    pub temp_local: bool,
    pub temp_dir: Option<String>,
    /// audio quality when re-encoding to mp3
    pub kbps: u32,
}

/// Path and duration of the merged file.
pub struct Done {
    pub path: PathBuf,
    pub duration: f64,
}

/// Move: rename, or copy and delete if it must go to another volume (e.g. a NAS).
fn move_file(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    std::fs::copy(from, to)?;
    std::fs::remove_file(from)
}

/// Video and audio encoder for re-encoding (as for the SponsorBlock fades: videotoolbox on Mac,
/// libx264 elsewhere).
fn encoder_args(inputs: &[InputInfo], plan: &Plan, kbps: u32) -> Result<Vec<String>, String> {
    if plan.audio_only {
        return Ok(vec!["-c:a".into(), "libmp3lame".into(), "-b:a".into(), format!("{kbps}k")]);
    }
    let encs = ffmpeg_encoders();
    let mut a: Vec<String> = if cfg!(target_os = "macos") && encs.contains("h264_videotoolbox") {
        // 1.4 times the source bitrate (the hardware encoder is less efficient), scaled by size
        let max_rate = inputs
            .iter()
            .filter(|i| i.bit_rate > 0)
            .map(|i| i.bit_rate as f64 * (plan.width as f64 * plan.height as f64) / (i.width.max(1) as f64 * i.height.max(1) as f64))
            .fold(0.0, f64::max);
        let rate = if max_rate > 0.0 { ((max_rate * 1.4) as i64).clamp(2_000_000, 60_000_000) } else { 8_000_000 };
        ["-c:v", "h264_videotoolbox", "-b:v", &rate.to_string(), "-allow_sw", "1"].map(String::from).to_vec()
    } else if encs.contains("libx264") {
        ["-c:v", "libx264", "-preset", "veryfast", "-crf", "18"].map(String::from).to_vec()
    } else {
        return Err("no h264 encoder".into());
    };
    a.extend(["-c:a", "aac", "-b:a", "192k"].map(String::from));
    Ok(a)
}

/// Run the merge. Progress 0–99%; can be cancelled with `spec.id` (Running). `on_plan`: the plan,
/// before ffmpeg starts (the card shows if it re-encodes, and why).
pub fn run(spec: &MergeSpec, running: &Running, on_plan: &dyn Fn(&Plan), progress: &dyn Fn(f64)) -> Result<Done, String> {
    let mut inputs = Vec::new();
    for p in &spec.paths {
        if !Path::new(p).is_file() {
            return Err(format!("missing:{p}"));
        }
        inputs.push(input_info(p).ok_or_else(|| format!("notmedia:{p}"))?);
    }
    let fade = spec.fade.clamp(0.0, 5.0);
    let plan = plan(&inputs, &spec.scale, fade > 0.0);
    if let Some(e) = plan.error {
        return Err(e);
    }
    on_plan(&plan);
    let folder = PathBuf::from(&spec.folder);
    if !folder.is_dir() {
        return Err("folder".into());
    }
    let ext = format!(".{}", plan.ext);
    let base = crate::media::unique_basename(&folder, &clean_output_name(&spec.name, &spec.fallback_name), &ext, &[]);
    let dest = folder.join(format!("{base}{ext}"));
    // the work files (list, metadata) always go to the system temp folder; the output too, if the
    // temporary files are on the local disk (only the finished file goes to the target folder, e.g.
    // a NAS)
    let work = make_job_temp(spec.temp_dir.as_deref().filter(|_| spec.temp_local), &spec.id).map_err(|e| e.to_string())?;
    let out = if spec.temp_local { work.join(format!("out{ext}")) } else { folder.join(format!(".{base}.merge-part{ext}")) };
    let result = (|| -> Result<(), String> {
        let titles: Vec<String> = (0..inputs.len()).map(|i| spec.titles.get(i).cloned().unwrap_or_default()).collect();
        let meta = work.join("meta.txt");
        let tags = vec![("title".to_string(), base.clone())];
        std::fs::write(&meta, ffmetadata(&tags, &chapters(&inputs, &titles))).map_err(|e| e.to_string())?;
        let meta_s = meta.to_string_lossy().into_owned();
        let mut args: Vec<String> = ["-hide_banner", "-nostdin", "-y"].map(String::from).to_vec();
        if plan.copy {
            let list = work.join("list.txt");
            let paths: Vec<&str> = spec.paths.iter().map(String::as_str).collect();
            std::fs::write(&list, concat_list(&paths)).map_err(|e| e.to_string())?;
            args.extend(["-f", "concat", "-safe", "0", "-i"].map(String::from));
            args.push(list.to_string_lossy().into_owned());
            args.extend(["-f".into(), "ffmetadata".into(), "-i".into(), meta_s]);
            if plan.audio_only {
                args.extend(["-map", "0:a:0"].map(String::from));
            } else {
                // V: the embedded cover image does not count as video
                args.extend(["-map", "0:V:0", "-map", "0:a:0?"].map(String::from));
            }
            args.extend(["-c", "copy", "-map_metadata", "1", "-map_chapters", "1"].map(String::from));
        } else {
            for p in &spec.paths {
                args.extend(["-i".into(), p.clone()]);
            }
            let meta_input = spec.paths.len();
            args.extend(["-f".into(), "ffmetadata".into(), "-i".into(), meta_s]);
            let graph = filter_graph(&inputs, &plan, fade);
            if graph.len() < 20000 {
                args.extend(["-filter_complex".into(), graph]);
            } else {
                // from a file for many videos (the command line length is limited on Windows),
                // ffmpeg 7+
                let script = work.join("filter.txt");
                std::fs::write(&script, graph).map_err(|e| e.to_string())?;
                args.extend(["-/filter_complex".into(), script.to_string_lossy().into_owned()]);
            }
            if !plan.audio_only {
                args.extend(["-map".into(), "[vout]".into()]);
            }
            args.extend(["-map".into(), "[aout]".into()]);
            args.extend(encoder_args(&inputs, &plan, spec.kbps)?);
            args.extend(["-map_metadata".into(), meta_input.to_string(), "-map_chapters".into(), meta_input.to_string()]);
        }
        match plan.ext.as_str() {
            "mp4" => args.extend(["-movflags".into(), "+faststart".into()]),
            "mp3" => args.extend(["-id3v2_version".into(), "3".into()]),
            _ => {}
        }
        args.extend(["-progress".into(), "pipe:1".into(), "-nostats".into(), "-loglevel".into(), "error".into()]);
        args.push(out.to_string_lossy().into_owned());
        run_ffmpeg(&args, running, &spec.id, plan.duration, progress)?;
        if !out.is_file() {
            return Err("ffmpeg".into());
        }
        move_file(&out, &dest).map_err(|e| e.to_string())
    })();
    running.finish(&spec.id);
    let _ = std::fs::remove_dir_all(&work);
    if let Err(e) = result {
        let _ = std::fs::remove_file(&out);
        if e != "cancelled" {
            log_error("merge", &e);
        }
        return Err(e);
    }
    Ok(Done { path: dest, duration: plan.duration })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn video(w: u32, h: u32, d: f64) -> InputInfo {
        InputInfo {
            path: format!("/v/{w}x{h}.mp4"), duration: d, width: w, height: h, fps: 25.0, has_video: true, has_audio: true,
            vcodec: "h264".into(), acodec: "aac".into(), pix_fmt: "yuv420p".into(), sample_rate: 48000, channels: 2,
            ..Default::default()
        }
    }

    fn audio(codec: &str) -> InputInfo {
        InputInfo { duration: 3.0, has_audio: true, acodec: codec.into(), sample_rate: 44100, channels: 2, ..Default::default() }
    }

    #[test]
    fn gyors_vagy_ujrakodolas() {
        let a = video(1920, 1080, 10.0);
        // identical, no transition: fast, mp4
        let p = plan(&[a.clone(), a.clone()], "largest", false);
        assert!(p.copy && p.same_size && p.error.is_none());
        assert_eq!((p.ext.as_str(), p.width, p.height, p.duration), ("mp4", 1920, 1080, 20.0));
        // with a fade always re-encoding
        assert!(!plan(&[a.clone(), a.clone()], "largest", true).copy);
        // different sizes: re-encoding to the largest size
        let b = video(1280, 720, 5.0);
        let p = plan(&[b.clone(), a.clone()], "largest", false);
        assert!(!p.copy && !p.same_size);
        assert_eq!((p.width, p.height), (1920, 1080));
        assert_eq!(plan(&[b.clone(), a.clone()], "first", false).width, 1280);
        // fixed height: if it matches the videos, it can stay fast; if not, re-encoding
        assert!(plan(&[a.clone(), a.clone()], "1080", false).copy);
        let p = plan(&[a.clone(), a.clone()], "720", false);
        assert!(!p.copy);
        assert_eq!((p.width, p.height), (1280, 720));
        // different frame rate or codec: re-encoding
        let mut c = a.clone();
        c.fps = 30.0;
        assert!(!plan(&[a.clone(), c], "largest", false).copy);
        let mut c = a.clone();
        c.acodec = "opus".into();
        assert!(!plan(&[a.clone(), c], "largest", false).copy);
        // a codec that does not fit mp4 goes to mkv in a fast merge
        let mut v = a.clone();
        v.vcodec = "vp8".into();
        assert_eq!(plan(&[v.clone(), v], "largest", false).ext, "mkv");
        // one file is too few
        assert_eq!(plan(std::slice::from_ref(&a), "largest", false).error.as_deref(), Some("few"));
    }

    #[test]
    fn hang_es_hdr() {
        let v = video(1920, 1080, 10.0);
        assert_eq!(plan(&[v.clone(), audio("mp3")], "largest", false).error.as_deref(), Some("mixed_audio"));
        let p = plan(&[audio("mp3"), audio("mp3")], "largest", false);
        assert!(p.copy && p.audio_only && p.error.is_none());
        assert_eq!(p.ext, "mp3");
        let p = plan(&[audio("mp3"), audio("aac")], "largest", false);
        assert!(!p.copy && p.audio_only);
        let mut h = v.clone();
        h.hdr = true;
        h.vcodec = "vp9".into();
        h.acodec = "opus".into();
        assert_eq!(plan(&[v.clone(), h.clone()], "largest", false).error.as_deref(), Some("mixed_hdr"));
        let p = plan(&[h.clone(), h.clone()], "largest", false);
        assert!(p.copy && p.error.is_none());
        assert_eq!(p.ext, "mkv");
        assert_eq!(plan(&[h.clone(), h.clone()], "largest", true).error.as_deref(), Some("hdr_encode"));
    }

    #[test]
    fn ujrakodolas_okai() {
        let a = video(1920, 1080, 10.0);
        assert!(plan(&[a.clone(), a.clone()], "largest", false).reasons.is_empty());
        let mut b = a.clone();
        b.fps = 50.0;
        b.acodec = "opus".into();
        b.sample_rate = 44100;
        let p = plan(&[a.clone(), b.clone(), a.clone()], "largest", false);
        assert_eq!(p.reasons, vec!["fps:25,50".to_string(), "audio:aac 48000 Hz,opus 44100 Hz".to_string()]);
        let c = video(1280, 720, 5.0);
        assert_eq!(plan(&[a.clone(), c], "largest", true).reasons, vec!["fade".to_string(), "size:1920x1080,1280x720".to_string()]);
        assert_eq!(plan(&[a.clone(), a.clone()], "720", false).reasons, vec!["scale".to_string()]);
        let mut q = a.clone();
        q.has_audio = false;
        assert_eq!(plan(&[a.clone(), q], "largest", false).reasons, vec!["audio_missing".to_string()]);
        assert_eq!(plan(&[audio("mp3"), audio("aac")], "largest", false).reasons, vec!["audio:mp3 44100 Hz,aac 44100 Hz".to_string()]);
        assert_eq!(plan(&[audio("aac"), audio("aac")], "largest", false).reasons, vec!["audio:aac".to_string()]);
    }

    #[test]
    fn fejezetek() {
        let ins = [video(1920, 1080, 10.5), video(1920, 1080, 4.0)];
        let ch = chapters(&ins, &["Első".into(), "Második".into()]);
        assert_eq!(ch, vec![(0.0, 10.5, "Első".into()), (10.5, 14.5, "Második".into())]);
    }

    #[test]
    fn szurolanc() {
        let mut quiet = video(1280, 720, 6.0);
        quiet.has_audio = false;
        let ins = [video(1920, 1080, 10.0), quiet, video(1920, 1080, 1.5)];
        let p = plan(&ins, "largest", true);
        let g = filter_graph(&ins, &p, 1.0);
        let parts: Vec<&str> = g.split(';').collect();
        // the first only fades at its end (10-1), the middle at both ends, the last only at its
        // start; for the short (1.5 s) video the fade is a third of its length
        assert!(parts[0].starts_with("[0:V:0]setpts=PTS-STARTPTS,scale=1920:1080:force_original_aspect_ratio=decrease,pad=1920:1080"));
        assert!(parts[0].ends_with(",fade=t=out:st=9.000:d=1.000[v0]"));
        assert!(!parts[0].contains("t=in"));
        assert!(parts[1].contains("afade=t=out:st=9.000:d=1.000[a0]"));
        assert!(parts[2].contains(",fade=t=in:st=0:d=1.000,fade=t=out:st=5.000:d=1.000[v1]"));
        // video without audio: silence for the video's length
        assert!(parts[3].starts_with("anullsrc=r=48000:cl=stereo,atrim=0:6.000"));
        assert!(parts[4].ends_with(",fade=t=in:st=0:d=0.500[v2]"));
        assert_eq!(*parts.last().unwrap(), "[v0][a0][v1][a1][v2][a2]concat=n=3:v=1:a=1[vout][aout]");
        // no fade without a transition
        let g = filter_graph(&ins, &plan(&ins, "largest", false), 0.0);
        assert!(!g.contains("fade"));
        // audio only
        let ins = [audio("mp3"), audio("aac")];
        let g = filter_graph(&ins, &plan(&ins, "largest", false), 0.0);
        assert!(!g.contains(":V:") && g.ends_with("[a0][a1]concat=n=2:v=0:a=1[aout]"));
    }

    #[test]
    fn lista_es_nev() {
        assert_eq!(concat_list(&["/a/b c.mp4", "/a/it's.mp4"]), "ffconcat version 1.0\nfile '/a/b c.mp4'\nfile '/a/it'\\''s.mp4'\n");
        assert_eq!(clean_output_name("  Nyaralás: 1/2 (egyben). ", "x"), "Nyaralás 12 (egyben)");
        assert_eq!(clean_output_name("...", "Merged video"), "Merged video");
        assert_eq!(clean_output_name("...", "?"), "merged");
    }

    /// Real merge with generated videos (needs ffmpeg): fast, re-encoding with different sizes,
    /// fade, video without audio, mp3, and cancelling:
    /// cargo test osszefuzes_valodi -- --ignored --nocapture
    #[test]
    #[ignore]
    fn osszefuzes_valodi() {
        crate::tools::use_debug_tools();
        let dir = tempfile::tempdir().unwrap();
        let ffmpeg = crate::tools::find("ffmpeg").expect("ffmpeg");
        let make = |name: &str, args: &[&str]| -> String {
            let out = dir.path().join(name);
            let ok = crate::system::quiet_command(&ffmpeg.to_string_lossy()).args(["-v", "error"]).args(args).arg("-y")
                .arg(&out).status().unwrap().success();
            assert!(ok, "{name}");
            out.to_string_lossy().into_owned()
        };
        let src = |size: &str, d: u32| format!("testsrc=duration={d}:size={size}:rate=25");
        let sine = |d: u32| format!("sine=duration={d}");
        let a = make("a.mp4", &["-f", "lavfi", "-i", &src("640x360", 3), "-f", "lavfi", "-i", &sine(3), "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"]);
        let b = make("b.mp4", &["-f", "lavfi", "-i", &src("640x360", 2), "-f", "lavfi", "-i", &sine(2), "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest"]);
        let c = make("c.mp4", &["-f", "lavfi", "-i", &src("320x240", 2), "-c:v", "libx264", "-pix_fmt", "yuv420p"]);
        let m1 = make("m1.mp3", &["-f", "lavfi", "-i", &sine(2), "-c:a", "libmp3lame"]);
        let m2 = make("m2.mp3", &["-f", "lavfi", "-i", &sine(3), "-c:a", "libmp3lame"]);
        // with an embedded cover image (like downloaded videos): the cover does not count as video
        let png = make("cover.png", &["-f", "lavfi", "-i", "color=red:size=320x180", "-frames:v", "1"]);
        let cov = make("cov.mp4", &["-i", &b, "-i", &png, "-map", "0", "-map", "1", "-c", "copy", "-disposition:v:1", "attached_pic"]);
        let running = Running::default();
        let spec = |id: &str, paths: &[&String], fade: f64| MergeSpec {
            id: id.into(), paths: paths.iter().map(|p| p.to_string()).collect(),
            titles: paths.iter().enumerate().map(|(i, _)| format!("Rész {}", i + 1)).collect(),
            scale: "largest".into(), fade, folder: dir.path().to_string_lossy().into(), name: format!("kész {id}"), fallback_name: String::new(),
            temp_local: true, temp_dir: None, kbps: 128,
        };
        let check = |done: &Done, secs: f64, chapters: usize| {
            let p = probe(&done.path).unwrap();
            println!("{} -> {:.2} mp, {:?}, fejezetek: {}", done.path.display(), p.duration, p.video.as_ref().map(|v| (v.0, v.1)), p.chapters.len());
            assert!((p.duration - secs).abs() < 0.3, "{} != {secs}", p.duration);
            assert_eq!(p.chapters.len(), chapters);
        };
        let d = run(&spec("gyors", &[&a, &b], 0.0), &running, &|_| {}, &|_| {}).unwrap();
        assert!(d.path.extension().unwrap() == "mp4");
        check(&d, 5.0, 2);
        let d = run(&spec("ujra", &[&a, &c, &b], 0.0), &running, &|_| {}, &|_| {}).unwrap();
        check(&d, 7.0, 3);
        assert_eq!(probe(&d.path).unwrap().video.unwrap().0, 640);
        let d = run(&spec("sotet", &[&a, &b], 0.8), &running, &|_| {}, &|_| {}).unwrap();
        check(&d, 5.0, 2);
        let d = run(&spec("borito", &[&a, &cov], 0.0), &running, &|_| {}, &|_| {}).unwrap();
        check(&d, 5.0, 2);
        let d = run(&spec("borito2", &[&cov, &c], 0.0), &running, &|_| {}, &|_| {}).unwrap();
        check(&d, 4.0, 2);
        let d = run(&spec("hang", &[&m1, &m2], 0.0), &running, &|_| {}, &|_| {}).unwrap();
        assert!(d.path.extension().unwrap() == "mp3");
        check(&d, 5.0, 2);
        // the same name a second time: _2 ending
        let d = run(&spec("gyors", &[&a, &b], 0.0), &running, &|_| {}, &|_| {}).unwrap();
        assert!(d.path.to_string_lossy().ends_with("kész gyors_2.mp4"));
        // cancelling: no partial file is left
        running.cancel("megszak");
        let before = std::fs::read_dir(dir.path()).unwrap().count();
        assert_eq!(run(&spec("megszak", &[&a, &c], 0.0), &running, &|_| {}, &|_| {}).err().as_deref(), Some("cancelled"));
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), before);
    }

    /// Real download (needs network) and merging the downloaded videos, as in the app (embedded
    /// cover, tags, chapters):
    /// cargo test letoltott_osszefuzese -- --ignored --nocapture
    #[test]
    #[ignore]
    fn letoltott_osszefuzese() {
        use crate::ytdlp::{JobEvent, JobSpec, run_job};
        crate::tools::use_debug_tools();
        let running = Running::default();
        let dir = tempfile::tempdir().unwrap();
        let mut paths = Vec::new();
        for (i, audio) in [(1, false), (2, false), (3, true), (4, true)] {
            let job = JobSpec {
                id: format!("d{i}"), url: "https://www.youtube.com/watch?v=jNQXAC9IVRw".into(),
                folder: dir.path().to_string_lossy().into(), basename: format!("zoo{i}"), audio, kbps: 128,
                height: Some(240), cookie_browser: "Nincs".into(), temp_local: true, embed_meta: true,
                ..Default::default()
            };
            let ch: tauri::ipc::Channel<JobEvent> = tauri::ipc::Channel::new(|_| Ok(()));
            run_job(&running, job, ch, &|b: &str| b.to_string());
            paths.push(dir.path().join(format!("zoo{i}.{}", if audio { "mp3" } else { "mp4" })).to_string_lossy().into_owned());
        }
        for (name, ps) in [("video", &paths[0..2]), ("hang", &paths[2..4])] {
            let infos: Vec<InputInfo> = ps.iter().map(|p| input_info(p).expect(p)).collect();
            let p = plan(&infos, "largest", false);
            println!("{name}: {p:?}");
            assert!(p.copy, "egyforma letöltések: gyors összefűzés");
            let spec = MergeSpec {
                id: name.into(), paths: ps.to_vec(), titles: vec!["Első".into(), "Második".into()], scale: "largest".into(),
                fade: 0.0, folder: dir.path().to_string_lossy().into(), name: format!("{name} (egyben)"), fallback_name: String::new(),
                temp_local: true, temp_dir: None, kbps: 128,
            };
            let done = run(&spec, &running, &|_| {}, &|_| {}).unwrap();
            let out = probe(&done.path).unwrap();
            println!("  -> {} {:.2} mp, fejezetek {:?}", done.path.display(), out.duration, out.chapters);
            assert!((out.duration - infos.iter().map(|i| i.duration).sum::<f64>()).abs() < 0.5);
            assert_eq!(out.chapters.len(), 2);
        }
    }
}
