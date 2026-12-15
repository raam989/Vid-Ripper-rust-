//! Finding the external tools (yt-dlp, ffmpeg, ffprobe, deno) and stopping processes.
//!
//! The portable app has the tools bundled next to it (Tauri "sidecar": in the executable's folder).
//! These are checked first, then the ones installed on the system.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex, OnceLock};

use crate::system::quiet_command;

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

/// The app's resource folder (on Mac .app/Contents/Resources); set at startup.
static RESOURCE_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn set_resource_dir(dir: PathBuf) {
    let _ = RESOURCE_DIR.set(plain_path(dir));
}

/// For manual tests: the bundled tools in the `target/debug` folder (the build copies them there).
/// It cannot be worked out from the test binary's location, because newer Cargo puts it elsewhere.
#[cfg(test)]
pub fn use_debug_tools() {
    set_resource_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("target").join("debug"));
}

/// On Windows Tauri returns the resource folder in `\\?\D:\...` ("verbatim") form. yt-dlp (Python)
/// does not handle it well: e.g. its crypto module (Cryptodome) fails to load. The plain form
/// (`D:\...`, on a network `\\host\share\...`) works everywhere.
pub fn plain_path(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{rest}"));
    }
    match text.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest),
        None => path,
    }
}

/// The app's own folders (where bundled tools are): the resource folder, its "media" folder (on
/// Mac ffmpeg, ffprobe and mpv with their shared libraries), the exe folder and the "tools"
/// folder next to the exe (the Windows portable build keeps the tools there, so the app folder
/// has only one .exe: the one that starts the app).
fn bundle_dirs() -> Vec<PathBuf> {
    let exe = exe_dir();
    let res = RESOURCE_DIR.get().cloned();
    res.clone()
        .into_iter()
        .chain(res.map(|d| d.join("media")))
        .chain(exe.clone())
        .chain(exe.map(|d| d.join("tools")))
        .collect()
}

/// System folders: Homebrew on Mac (an app started from Finder does not see it in PATH; only a
/// fallback next to the bundled ffmpeg and mpv, e.g. during development), and PATH.
fn system_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if cfg!(target_os = "macos") {
        dirs.push("/opt/homebrew/bin".into());
        dirs.push("/usr/local/bin".into());
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    dirs
}

/// The first existing path of the tool in the given folders. In each place its own subfolder is
/// checked first (the folder build of yt-dlp: yt-dlp/yt-dlp; the Linux mpv: mpv/usr/bin/mpv), then
/// directly.
fn find_in(dirs: Vec<PathBuf>, name: &str) -> Option<PathBuf> {
    let file = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    dirs.into_iter()
        .flat_map(|d| [d.join(name).join(&file), d.join(name).join("usr").join("bin").join(&file), d.join(&file)])
        .find(|p| p.is_file())
}

/// Full path of the tool, or None if not found: bundled first, then the system one.
pub fn find(name: &str) -> Option<PathBuf> {
    find_in(bundle_dirs().into_iter().chain(system_dirs()).collect(), name)
}

/// Only a tool bundled with the app (for the self-test).
pub fn find_bundled(name: &str) -> Option<PathBuf> {
    find_in(bundle_dirs(), name)
}

/// mpv. On Linux the system one is preferred (it matches the system's graphics drivers), the
/// bundled one is a fallback; on Windows and Mac the bundled one (if missing, the system one).
pub fn find_mpv() -> Option<PathBuf> {
    if cfg!(target_os = "linux") {
        find_in(system_dirs(), "mpv").or_else(|| find_bundled("mpv"))
    } else {
        find("mpv")
    }
}

/// The Vulkan driver manifest of a bundled mpv (on Mac media/vulkan/MoltenVK_icd.json, made by
/// fetch-tools.mjs), if that mpv has one next to it; None for a system mpv.
pub fn bundled_vulkan_driver(mpv: &Path) -> Option<PathBuf> {
    let icd = mpv.parent()?.join("vulkan").join("MoltenVK_icd.json");
    icd.is_file().then_some(icd)
}

/// Remembered versions and capabilities per path (yt-dlp and deno versions share one table, their
/// paths differ). After an update a new program sits at the same path, so installing clears them
/// (`forget_tool_info`), otherwise the old version would show.
static VERSION_CACHE: LazyLock<Mutex<HashMap<PathBuf, String>>> = LazyLock::new(Mutex::default);
static IMPERSONATE_CACHE: LazyLock<Mutex<HashMap<PathBuf, bool>>> = LazyLock::new(Mutex::default);

/// Forget the remembered versions and capabilities (after updating yt-dlp or deno).
pub fn forget_tool_info() {
    VERSION_CACHE.lock().unwrap().clear();
    IMPERSONATE_CACHE.lock().unwrap().clear();
}

/// Whether the bundled yt-dlp supports browser impersonation (curl_cffi). Checked once, then
/// remembered.
pub fn has_impersonate(ytdlp: &Path) -> bool {
    // remembered per path (after an update a different yt-dlp runs)
    if let Some(v) = IMPERSONATE_CACHE.lock().unwrap().get(ytdlp) {
        return *v;
    }
    let v = quiet_command(&ytdlp.to_string_lossy())
        .args(["--ignore-config", "--list-impersonate-targets"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("curl_cffi"))
        .unwrap_or(false);
    IMPERSONATE_CACHE.lock().unwrap().insert(ytdlp.to_path_buf(), v);
    v
}

/// yt-dlp version (e.g. "2026.11.23"): from the VERSION file next to it, otherwise --version.
pub fn ytdlp_version(ytdlp: &Path) -> String {
    if let Some(v) = VERSION_CACHE.lock().unwrap().get(ytdlp) {
        return v.clone();
    }
    let from_file = ytdlp.parent().and_then(|d| std::fs::read_to_string(d.join("VERSION")).ok());
    let v = from_file
        .or_else(|| {
            quiet_command(&ytdlp.to_string_lossy())
                .arg("--version")
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .output()
                .ok()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
        })
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    VERSION_CACHE.lock().unwrap().insert(ytdlp.to_path_buf(), v.clone());
    v
}

/// For comparing versions: "2026.11.23.1" -> [2026, 11, 23, 1].
pub fn version_key(v: &str) -> Vec<u64> {
    v.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect()
}

/// deno version from the first line of `deno --version` ("deno 2.9.8 (stable, ...)" -> "2.9.8").
pub fn parse_deno_version(out: &str) -> String {
    out.lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .filter(|v| v.chars().next().is_some_and(|c| c.is_ascii_digit()))
        .unwrap_or_default()
        .to_string()
}

/// deno version: from the VERSION file next to it (written by the updater), otherwise --version.
pub fn deno_version(deno: &Path) -> String {
    if let Some(v) = VERSION_CACHE.lock().unwrap().get(deno) {
        return v.clone();
    }
    let from_file = deno.parent().and_then(|d| std::fs::read_to_string(d.join("VERSION")).ok()).map(|s| s.trim().to_string());
    let v = from_file.filter(|v| !v.is_empty()).unwrap_or_else(|| {
        quiet_command(&deno.to_string_lossy())
            .arg("--version")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map(|o| parse_deno_version(&String::from_utf8_lossy(&o.stdout)))
            .unwrap_or_default()
    });
    VERSION_CACHE.lock().unwrap().insert(deno.to_path_buf(), v.clone());
    v
}

/// deno: the updated one (in the data folder's deno/) if newer than the bundled one; otherwise the
/// bundled one, finally the system one (same rule as for yt-dlp).
pub fn find_deno() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "deno.exe" } else { "deno" };
    let updated = crate::paths::app_data_dir().join("deno").join(exe);
    let bundled = find("deno");
    match (updated.is_file(), bundled) {
        (true, Some(b)) if version_key(&deno_version(&updated)) > version_key(&deno_version(&b)) => Some(updated),
        (true, None) => Some(updated),
        (_, b) => b,
    }
}

/// yt-dlp: the updated one (in the data folder) if newer than the bundled one; otherwise the
/// bundled one, finally the system one.
pub fn find_ytdlp() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
    let updated = crate::paths::app_data_dir().join("yt-dlp").join(exe);
    let bundled = find("yt-dlp");
    match (updated.is_file(), bundled) {
        (true, Some(b)) if version_key(&ytdlp_version(&updated)) > version_key(&ytdlp_version(&b)) => Some(updated),
        (true, None) => Some(updated),
        (_, b) => b,
    }
}

/// Common yt-dlp options: no config file is read, the JavaScript runtime (deno, needed for YouTube)
/// and ffmpeg come from the bundle.
pub fn ytdlp_base_args(ytdlp: &Path, cookie_browser: &str) -> Vec<String> {
    // --encoding utf-8: otherwise on Windows yt-dlp writes file names in the old code page (some
    // accented letters are even dropped), so the path of the finished file would come back wrong
    let mut args: Vec<String> =
        vec!["--ignore-config".into(), "--no-colors".into(), "--encoding".into(), "utf-8".into()];
    // the JavaScript runtime option exists since yt-dlp 2025.11 (an older one would stop on the
    // unknown option)
    let js_ok = version_key(&ytdlp_version(ytdlp)) >= vec![2025, 11];
    if let Some(deno) = find_deno().filter(|_| js_ok) {
        args.push("--js-runtimes".into());
        args.push(format!("deno:{}", deno.to_string_lossy()));
    }
    if let Some(ffmpeg) = find("ffmpeg") {
        args.push("--ffmpeg-location".into());
        args.push(ffmpeg.to_string_lossy().into_owned());
    }
    if has_impersonate(ytdlp) {
        args.push("--impersonate".into());
        args.push("chrome".into());
    }
    // the browser name, or a related browser name plus the data folder (see browsers.rs)
    if let Some(spec) = crate::browsers::ytdlp_spec(cookie_browser) {
        args.push("--cookies-from-browser".into());
        args.push(spec);
    }
    args
}

/// Start the process in a new process group (Unix), so it can be stopped together with its children
/// (e.g. ffmpeg). On Windows taskkill /T does the same.
pub fn own_group(cmd: &mut std::process::Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let _ = cmd;
}

/// Stop the process and all its children. Gently first, by force a little later.
pub fn kill_tree(pid: u32) {
    #[cfg(unix)]
    {
        let pgid = pid as i32;
        // SAFETY: kill only sends a signal to the group, it touches no memory
        unsafe {
            libc::kill(-pgid, libc::SIGTERM);
        }
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(1500));
            unsafe {
                libc::kill(-pgid, libc::SIGKILL);
            }
        });
    }
    #[cfg(windows)]
    {
        let _ = quiet_command("taskkill")
            .args(["/PID", &pid.to_string(), "/T", "/F"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

/// Show the file in the file manager. "file" if it showed the file; "folder" if the file is gone so
/// it opened its folder; None if neither worked.
pub fn reveal_path(path: &Path) -> Option<&'static str> {
    let folder = path.parent()?;
    let (kind, program, args): (&str, &str, Vec<String>) = if path.exists() {
        let p = path.to_string_lossy().into_owned();
        if cfg!(target_os = "macos") {
            ("file", "open", vec!["-R".into(), p])
        } else if cfg!(windows) {
            ("file", "explorer", vec![format!("/select,{p}")])
        } else {
            // Linux has no general "select": open the folder
            ("file", "xdg-open", vec![folder.to_string_lossy().into_owned()])
        }
    } else if folder.is_dir() {
        let f = folder.to_string_lossy().into_owned();
        let program = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(windows) {
            "explorer"
        } else {
            "xdg-open"
        };
        ("folder", program, vec![f])
    } else {
        return None;
    };
    let status = quiet_command(program)
        .args(&args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    // Explorer returns 1 even on success
    match status {
        Ok(s) if s.success() || cfg!(windows) => Some(kind),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sima_utvonal() {
        assert_eq!(plain_path(PathBuf::from(r"\\?\D:\a\b")), PathBuf::from(r"D:\a\b"));
        assert_eq!(plain_path(PathBuf::from(r"\\?\UNC\nas\video\x")), PathBuf::from(r"\\nas\video\x"));
        assert_eq!(plain_path(PathBuf::from(r"D:\a")), PathBuf::from(r"D:\a"));
        assert_eq!(plain_path(PathBuf::from("/Applications/x")), PathBuf::from("/Applications/x"));
    }

    /// After an update a new version sits at the same path: after forgetting, that one shows.
    #[test]
    fn verzio_gyorsitotar_torlese() {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("yt-dlp");
        std::fs::write(&exe, b"").unwrap();
        std::fs::write(dir.path().join("VERSION"), "2025.01.01\n").unwrap();
        assert_eq!(ytdlp_version(&exe), "2025.01.01");
        std::fs::write(dir.path().join("VERSION"), "2026.02.02\n").unwrap();
        assert_eq!(ytdlp_version(&exe), "2025.01.01"); // remembered
        forget_tool_info();
        assert_eq!(ytdlp_version(&exe), "2026.02.02");
    }

    #[test]
    fn deno_verzio() {
        let out = "deno 2.9.8 (stable, release, aarch64-apple-darwin)\nv8 14.5\ntypescript 5.9.2\n";
        assert_eq!(parse_deno_version(out), "2.9.8");
        assert_eq!(parse_deno_version(""), "");
        assert_eq!(parse_deno_version("error: valami"), "");
    }
}
