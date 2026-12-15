//! Updating yt-dlp and deno from the app.
//!
//! The folder ("onedir") build of yt-dlp from its official GitHub release goes into the data folder
//! (yt-dlp/), checked against SHA2-256SUMS; it is used from the next download on
//! (tools::find_ytdlp), no restart needed.
//!
//! deno (yt-dlp runs YouTube's JavaScript with it) is updated the same way: the platform zip of the
//! official GitHub release, checked with the .sha256sum next to it, goes into the data folder's
//! deno/ (tools::find_deno). A newer yt-dlp may need a newer deno, and this way it can be updated
//! without a new app release.

use std::io::Read;
use std::path::Path;

use serde::Serialize;
use serde_json::Value;

use crate::paths;
use crate::tools;

const RELEASES_API: &str = "https://api.github.com/repos/yt-dlp/yt-dlp/releases/latest";
const DOWNLOAD: &str = "https://github.com/yt-dlp/yt-dlp/releases/download";
const DENO_API: &str = "https://api.github.com/repos/denoland/deno/releases/latest";
const DENO_DOWNLOAD: &str = "https://github.com/denoland/deno/releases/download";

/// Name of the platform's deno asset in the release (the Rust target name, e.g.
/// aarch64-apple-darwin).
fn deno_asset() -> String {
    let arch = if cfg!(target_arch = "aarch64") { "aarch64" } else { "x86_64" };
    let os = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else if cfg!(windows) {
        "pc-windows-msvc"
    } else {
        "unknown-linux-gnu"
    };
    format!("deno-{arch}-{os}.zip")
}

/// Name of the platform's folder build of yt-dlp in the release.
fn asset_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "yt-dlp_macos.zip"
    } else if cfg!(windows) {
        if cfg!(target_arch = "aarch64") { "yt-dlp_win_arm64.zip" } else { "yt-dlp_win.zip" }
    } else if cfg!(target_arch = "aarch64") {
        "yt-dlp_linux_aarch64.zip"
    } else {
        "yt-dlp_linux.zip"
    }
}

fn agent() -> String {
    format!("Vid-Ripper/{}", crate::APP_VERSION)
}

#[derive(Serialize, Clone)]
pub struct Versions {
    /// version of the yt-dlp in use (empty if none)
    pub current: String,
    /// the version bundled with the app
    pub bundled: String,
    /// version of the update downloaded into the data folder (empty if none)
    pub updated: String,
}

pub fn versions() -> Versions {
    let exe = if cfg!(windows) { "yt-dlp.exe" } else { "yt-dlp" };
    let updated = paths::app_data_dir().join("yt-dlp").join(exe);
    Versions {
        current: tools::find_ytdlp().map(|p| tools::ytdlp_version(&p)).unwrap_or_default(),
        bundled: tools::find("yt-dlp").map(|p| tools::ytdlp_version(&p)).unwrap_or_default(),
        updated: if updated.is_file() { tools::ytdlp_version(&updated) } else { String::new() },
    }
}

/// Latest yt-dlp release version (e.g. "2026.11.23"), or an error (no internet).
pub fn latest_version() -> Result<String, String> {
    latest_tag(RELEASES_API)
}

/// Latest deno release version without "v" (e.g. "2.9.8").
pub fn deno_latest() -> Result<String, String> {
    Ok(latest_tag(DENO_API)?.trim_start_matches('v').to_string())
}

/// Version of the deno in use (empty if none).
pub fn deno_current() -> String {
    tools::find_deno().map(|p| tools::deno_version(&p)).unwrap_or_default()
}

/// Tag (tag_name) of a GitHub repo's latest release.
fn latest_tag(api: &str) -> Result<String, String> {
    let mut resp = ureq::get(api)
        .header("User-Agent", &agent())
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|e| e.to_string())?;
    let data: Value = serde_json::from_str(&resp.body_mut().read_to_string().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    data["tag_name"].as_str().map(String::from).filter(|s| !s.is_empty()).ok_or_else(|| "no tag".into())
}

/// Comparable key for the app version: 5.1.1 < 5.2-dev1 < 5.2 < 5.2r-dev1 < 5.2r < 5.2.1 (the "r"
/// marked early Rust builds).
pub fn app_version_key(v: &str) -> Option<(Vec<u64>, u8, u8, u64)> {
    static RE: std::sync::LazyLock<regex::Regex> =
        std::sync::LazyLock::new(|| regex::Regex::new(r"^v?(\d+(?:\.\d+)*)(r)?(?:-dev(\d+))?$").unwrap());
    let c = RE.captures(v.trim())?;
    let mut nums: Vec<u64> = c[1].split('.').filter_map(|x| x.parse().ok()).collect();
    nums.resize(3.max(nums.len()), 0);
    let rust = u8::from(c.get(2).is_some());
    Some(match c.get(3) {
        Some(d) => (nums, rust, 0, d.as_str().parse().unwrap_or(0)),
        None => (nums, rust, 1, 0),
    })
}

/// The latest public release version if newer than this one (drafts and pre-releases are skipped);
/// otherwise, or on error, None.
pub fn app_update_available() -> Option<String> {
    let mut resp = ureq::get("https://api.github.com/repos/raam989/Vid-Ripper-rust-/releases/latest")
        .header("User-Agent", &agent())
        .header("Accept", "application/vnd.github+json")
        .call()
        .ok()?;
    let data: Value = serde_json::from_str(&resp.body_mut().read_to_string().ok()?).ok()?;
    if data["draft"].as_bool() == Some(true) || data["prerelease"].as_bool() == Some(true) {
        return None;
    }
    let tag = data["tag_name"].as_str()?.trim_start_matches('v').to_string();
    (app_version_key(&tag)? > app_version_key(crate::APP_VERSION)?).then_some(tag)
}

pub fn is_newer(a: &str, b: &str) -> bool {
    tools::version_key(a) > tools::version_key(b)
}

/// Download a file into memory; `progress` gets (downloaded, total) bytes.
fn download(url: &str, progress: &dyn Fn(u64, u64)) -> Result<Vec<u8>, String> {
    let mut resp = ureq::get(url).header("User-Agent", &agent()).call().map_err(|e| e.to_string())?;
    let total: u64 = resp.headers().get("content-length").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).unwrap_or(0);
    let mut reader = resp.body_mut().with_config().limit(500_000_000).reader();
    let mut data = Vec::with_capacity(total as usize);
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
        progress(data.len() as u64, total);
    }
    Ok(data)
}

/// Download a small text file (checksums).
fn download_text(url: &str) -> Result<String, String> {
    let mut resp = ureq::get(url).header("User-Agent", &agent()).call().map_err(|e| e.to_string())?;
    resp.body_mut().read_to_string().map_err(|e| e.to_string())
}

// Install errors go to the UI as short codes (the UI translates them, updates.svelte.ts):
// "checksum" (the downloaded file is damaged), "nochecksum" (the checksum cannot be read),
// "notinpackage" (the program is missing from the package), "nostart" (the new program does not
// start), "inuse: <system message>" (the old program is running). Network errors keep their own
// text.

/// Does the SHA-256 of the downloaded data match the expected value.
fn check_sha256(data: &[u8], want: &str) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    let got: String = Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
    if got != want.to_lowercase() {
        return Err("checksum".into()); // the downloaded file is damaged
    }
    Ok(())
}

/// Unpack the zip into `new_dir`, find the program called `name`, give it a fixed name (name /
/// name.exe), make it executable and remove the quarantine flag on Mac. Returns the program's path.
fn unpack(data: Vec<u8>, new_dir: &Path, name: &str) -> Result<std::path::PathBuf, String> {
    let _ = std::fs::remove_dir_all(new_dir);
    std::fs::create_dir_all(new_dir).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|e| e.to_string())?;
    zip.extract(new_dir).map_err(|e| e.to_string())?;
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    let main = std::fs::read_dir(new_dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .find(|p| p.is_file() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(name)))
        .ok_or_else(|| "notinpackage".to_string())?; // the program is missing from the package
    let target = new_dir.join(exe);
    if main != target {
        std::fs::rename(&main, &target).map_err(|e| e.to_string())?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755));
    }
    // on Mac a downloaded program may get quarantined: not needed in our own folder
    #[cfg(target_os = "macos")]
    {
        let _ = crate::system::quiet_command("xattr").args(["-dr", "com.apple.quarantine"]).arg(new_dir).status();
    }
    Ok(target)
}

/// Try the unpacked program (`--version`), write the VERSION file, finally replace the old folder.
/// If anything fails, the new folder is deleted and the old one stays.
fn finish(new_dir: &Path, target_dir: &Path, program: Result<std::path::PathBuf, String>,
          version_of: impl Fn(&str) -> String) -> Result<String, String> {
    let result = program.and_then(|prog| {
        let out = crate::system::quiet_command(&prog.to_string_lossy()).arg("--version").output().map_err(|e| e.to_string())?;
        let ver = version_of(&String::from_utf8_lossy(&out.stdout));
        if !out.status.success() || ver.is_empty() {
            return Err("nostart".into()); // the new program does not start
        }
        std::fs::write(new_dir.join("VERSION"), format!("{ver}\n")).map_err(|e| e.to_string())?;
        Ok(ver)
    });
    match result {
        Ok(ver) => {
            replace_dir(new_dir, target_dir)?;
            Ok(ver)
        }
        Err(e) => {
            let _ = std::fs::remove_dir_all(new_dir);
            Err(e)
        }
    }
}

/// Download and install the given yt-dlp version into the data folder. `progress` gets (downloaded,
/// total) bytes. Returns the version after a successful install.
pub fn install(version: &str, progress: &dyn Fn(u64, u64)) -> Result<String, String> {
    let asset = asset_name();
    // the checksum from the release's SHA2-256SUMS file
    let sums = download_text(&format!("{DOWNLOAD}/{version}/SHA2-256SUMS"))?;
    let want = sums
        .lines()
        .filter_map(|l| l.split_once(char::is_whitespace))
        .find(|(_, name)| name.trim() == asset)
        .map(|(h, _)| h.trim().to_lowercase())
        .ok_or_else(|| "nochecksum".to_string())?; // not listed in SHA2-256SUMS
    let data = download(&format!("{DOWNLOAD}/{version}/{asset}"), progress)?;
    check_sha256(&data, &want)?;
    // unpack into a new folder, replace the old one only after a successful test
    let base = paths::app_data_dir();
    let new_dir = base.join("yt-dlp.new");
    let program = unpack(data, &new_dir, "yt-dlp");
    finish(&new_dir, &base.join("yt-dlp"), program, |out| out.trim().to_string())
}

/// Download and install the given deno version ("2.9.8") into the data folder's deno/.
pub fn install_deno(version: &str, progress: &dyn Fn(u64, u64)) -> Result<String, String> {
    let asset = deno_asset();
    let url = format!("{DENO_DOWNLOAD}/v{version}/{asset}");
    // the .sha256sum file: "<64 hex>  deno-....zip"
    let sums = download_text(&format!("{url}.sha256sum"))?;
    let want = sums
        .split_whitespace()
        .find(|w| w.len() == 64 && w.chars().all(|c| c.is_ascii_hexdigit()))
        .ok_or("nochecksum")? // the deno checksum cannot be read
        .to_string();
    let data = download(&url, progress)?;
    check_sha256(&data, &want)?;
    let base = paths::app_data_dir();
    let new_dir = base.join("deno.new");
    let program = unpack(data, &new_dir, "deno");
    finish(&new_dir, &base.join("deno"), program, tools::parse_deno_version)
}

/// Replace the old folder with the new one (the old one is moved aside first, so it is restored on
/// error).
fn replace_dir(new_dir: &Path, target: &Path) -> Result<(), String> {
    let old = target.with_extension("old");
    let _ = std::fs::remove_dir_all(&old);
    if target.exists() {
        std::fs::rename(target, &old).map_err(|e| format!("inuse: {e}"))?; // the old program is running now
    }
    if let Err(e) = std::fs::rename(new_dir, target) {
        let _ = std::fs::rename(&old, target);
        return Err(e.to_string());
    }
    let _ = std::fs::remove_dir_all(&old);
    // a new program now sits at the same path: the remembered old version must not count
    tools::forget_tool_info();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_verzio_sorrend() {
        // 5.1.1 < 5.2-dev1 < 5.2-dev2 < 5.2 < 5.2r-dev1 < 5.2r < 5.2.1 < 6.0 < 6.1-dev1 < 6.1-dev2
        // < 6.1
        let order = ["5.1.1", "5.2-dev1", "5.2-dev2", "5.2", "5.2r-dev1", "5.2r", "5.2.1", "6.0", "6.1-dev1", "6.1-dev2", "6.1"];
        for w in order.windows(2) {
            assert!(app_version_key(w[0]) < app_version_key(w[1]), "{} < {}", w[0], w[1]);
        }
        assert!(app_version_key("rossz").is_none());
        assert_eq!(app_version_key("v5.2"), app_version_key("5.2"));
    }

    /// Manual network test: the latest deno for real, into a temporary data folder. Run:
    /// VIDRIPPER_DATA_DIR=/tmp/something cargo test deno_frissites -- --ignored
    #[test]
    #[ignore]
    fn deno_frissites() {
        let data = paths::app_data_dir();
        assert!(std::env::var_os("VIDRIPPER_DATA_DIR").is_some(), "ideiglenes adatmappa kell");
        let latest = deno_latest().unwrap();
        let ver = install_deno(&latest, &|_, _| {}).unwrap();
        assert_eq!(ver, latest);
        let exe = data.join("deno").join(if cfg!(windows) { "deno.exe" } else { "deno" });
        assert_eq!(tools::deno_version(&exe), latest);
        assert!(!data.join("deno.new").exists() && !data.join("deno.old").exists());
        // a second time too (replacing the old folder)
        assert_eq!(install_deno(&latest, &|_, _| {}).unwrap(), latest);
    }

    /// Manual network test: the latest yt-dlp for real, into a temporary data folder. Run:
    /// VIDRIPPER_DATA_DIR=/tmp/something cargo test ytdlp_frissites -- --ignored
    #[test]
    #[ignore]
    fn ytdlp_frissites() {
        assert!(std::env::var_os("VIDRIPPER_DATA_DIR").is_some(), "ideiglenes adatmappa kell");
        let latest = latest_version().unwrap();
        assert_eq!(install(&latest, &|_, _| {}).unwrap(), latest);
        assert_eq!(versions().updated, latest);
    }

    #[test]
    fn deno_csomag() {
        let a = deno_asset();
        assert!(a.starts_with("deno-") && a.ends_with(".zip"));
        if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
            assert_eq!(a, "deno-aarch64-apple-darwin.zip");
        }
    }

    #[test]
    fn verziok() {
        assert!(is_newer("2026.11.23", "2024.03.10"));
        assert!(is_newer("2026.11.23.1", "2026.11.23"));
        assert!(!is_newer("2024.03.10", "2024.03.10"));
        assert!(is_newer("2026.1.2", "2025.12.31"));
    }

    /// Install the latest yt-dlp into a temporary data folder (needs network): cargo test
    /// frissites_valodi -- --ignored --nocapture
    #[test]
    #[ignore]
    fn frissites_valodi() {
        let dir = tempfile::tempdir().unwrap();
        unsafe { std::env::set_var("VIDRIPPER_DATA_DIR", dir.path()) };
        let latest = latest_version().unwrap();
        let last = std::sync::Mutex::new((0u64, 0u64));
        let ver = install(&latest, &|d, t| *last.lock().unwrap() = (d, t)).unwrap();
        println!("legújabb: {latest}, telepítve: {ver}, letöltve: {:?}", last.lock().unwrap());
        assert_eq!(tools::version_key(&ver), tools::version_key(&latest));
        // once more: replacing the existing folder
        assert!(install(&latest, &|_, _| {}).is_ok());
    }
}
