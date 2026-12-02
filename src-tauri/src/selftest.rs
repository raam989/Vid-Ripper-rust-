//! Self-test for checking a build. Run: `vid-ripper --selftest` (Mac:
//! "/Applications/Vid-Ripper.app/Contents/MacOS/vid-ripper" --selftest).
//!
//! Prints the app version, the data folder and which external tools would be used. If a tool meant
//! to be bundled is missing or does not start, it exits with code 1, so the GitHub build can check
//! it.

use std::io::Write;
use std::path::Path;
use std::process::Stdio;

use crate::system::quiet_command;
use crate::{paths, tools, APP_NAME, APP_VERSION};

/// Like `println!`, but does not panic if the output was closed (e.g. `| head`).
macro_rules! say {
    ($($arg:tt)*) => { let _ = writeln!(std::io::stdout(), $($arg)*); };
}

pub fn requested() -> bool {
    std::env::args().any(|a| a == "--selftest")
}

/// First output line of the tool (e.g. "ffmpeg version 8.0 ..."), or the error text.
fn first_line(path: &Path, flag: &str) -> Result<String, String> {
    let out = quiet_command(&path.to_string_lossy())
        .arg(flag)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(format!("kilépési kód: {}", out.status));
    }
    Ok(String::from_utf8_lossy(&out.stdout).lines().next().unwrap_or("").trim().to_string())
}

/// Run the self-test; the returned number is the exit code.
pub fn run(resource_dir: Option<&Path>) -> i32 {
    attach_console();
    say!("{APP_NAME} {APP_VERSION} ({} {})", std::env::consts::OS, std::env::consts::ARCH);
    say!("adatmappa: {}", paths::app_data_dir().display());
    if let Some(dir) = resource_dir {
        say!("erőforrások: {}", dir.display());
    }
    // what is in the package must be there: ffmpeg, ffprobe and mpv on every system (on Mac in
    // Contents/Resources/media)
    let bundled_media = true;
    let checks: [(&str, &str, bool); 6] = [
        ("yt-dlp", "--version", true),
        ("deno", "--version", true),
        ("ffmpeg", "-version", bundled_media),
        ("ffprobe", "-version", bundled_media),
        ("mpv", "--version", false),
        // mpv is in the package too (on Linux the system one is preferred)
        ("mpv (csomagolt)", "--version", bundled_media),
    ];
    let mut failed = false;
    for (name, flag, required) in checks {
        let path = match name {
            "yt-dlp" => tools::find_ytdlp(),
            "mpv" => tools::find_mpv(),
            "mpv (csomagolt)" => tools::find_bundled("mpv"),
            // check the bundled one: the build machine may have its own (Homebrew on Mac), which
            // would hide a tool missing from the package
            "ffmpeg" | "ffprobe" => tools::find_bundled(name),
            _ => tools::find(name),
        };
        let line = match &path {
            None => "nincs".to_string(),
            Some(p) => match first_line(p, flag) {
                Ok(first) => format!("{}  {first}", p.display()),
                Err(e) => format!("{}  HIBA: {e}", p.display()),
            },
        };
        let bad = path.is_none() || line.contains("  HIBA: ");
        if bad && required {
            failed = true;
        }
        let mark = if bad && required { "  <- HIÁNYZIK A CSOMAGBÓL" } else { "" };
        say!("{name}: {line}{mark}");
    }
    if let Some(ytdlp) = tools::find_ytdlp() {
        say!("yt-dlp böngészőként megjelenés (curl_cffi): {}", tools::has_impersonate(&ytdlp));
    }
    say!("{}", if failed { "EREDMÉNY: HIBA" } else { "EREDMÉNY: OK" });
    i32::from(failed)
}

/// The Windows app is a GUI program (no console), so output would not show. If it was started from
/// a command line we attach to that console; if output is redirected (to a file or pipe, e.g. in
/// the GitHub build) we leave it.
fn attach_console() {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Console::{
            AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
        };
        let out = GetStdHandle(STD_OUTPUT_HANDLE);
        if out.is_null() || out as isize == -1 {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}
