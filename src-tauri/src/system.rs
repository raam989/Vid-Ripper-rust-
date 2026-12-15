//! Platform queries: dark/light mode, accent color, language.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;

/// External command without a console window (without CREATE_NO_WINDOW a black window would flash
/// on Windows).
pub fn quiet_command(program: &str) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    cmd
}

/// Output of an external program line by line. Invalid UTF-8 bytes become "�" and reading never
/// stops (`lines()` would stop at the first bad line). This matters: if we close the pipe early,
/// the program's next write fails (on Windows yt-dlp stops with "[Errno 22] Invalid argument").
pub fn lossy_lines<R: std::io::Read>(reader: R) -> impl Iterator<Item = String> {
    use std::io::BufRead;
    let mut reader = std::io::BufReader::new(reader);
    std::iter::from_fn(move || {
        let mut buf = Vec::new();
        match reader.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => None,
            Ok(_) => {
                while matches!(buf.last(), Some(b'\n' | b'\r')) {
                    buf.pop();
                }
                Some(String::from_utf8_lossy(&buf).into_owned())
            }
        }
    })
}

/// Time limit for ffprobe (it only reads the start of the file, but on a slow NAS even that can
/// take a while).
pub const PROBE_LIMIT: Duration = Duration::from_secs(30);
/// Time limit for grabbing one frame (thumbnail); seeking to 10% takes longer in a big file.
pub const FRAME_LIMIT: Duration = Duration::from_secs(60);

/// Run an external program with a time limit: its output (stdout), or None if it did not start or
/// ran past the limit (then it is stopped). Input is closed, the error output is dropped. A
/// separate thread reads the output, so a large output (e.g. a PNG image) cannot block the program.
/// Needed because a damaged file or a slow NAS can make ffprobe/ffmpeg wait forever, and the UI
/// progress (e.g. "Add video…") would get stuck.
pub fn output_with_timeout(cmd: &mut Command, limit: Duration) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
    reader.join().ok()
}

/// Run a short command for at most 1.5 s: (success, output).
#[allow(dead_code)]
fn run_quiet(program: &str, args: &[&str]) -> (bool, String) {
    let child = quiet_command(program)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let Ok(mut child) = child else { return (false, String::new()) };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if start.elapsed() < Duration::from_millis(1500) => {
                std::thread::sleep(Duration::from_millis(10))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return (false, String::new());
            }
        }
    }
    match child.wait_with_output() {
        Ok(out) => (out.status.success(), String::from_utf8_lossy(&out.stdout).trim().to_string()),
        Err(_) => (false, String::new()),
    }
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Appearance {
    /// "dark" or "light"
    pub mode: String,
    /// the system accent color (#rrggbb), if readable
    pub accent: Option<String>,
}

/// AppleAccentColor values -> (dark, light)
#[allow(dead_code)]
fn mac_accent(code: &str) -> Option<(&'static str, &'static str)> {
    Some(match code {
        "-1" => ("#98989d", "#8e8e93"),
        "0" => ("#ff453a", "#ff3b30"),
        "1" => ("#ff9f0a", "#ff9500"),
        "2" => ("#ffd60a", "#ffcc00"),
        "3" => ("#32d74b", "#28cd41"),
        "4" => ("#0a84ff", "#007aff"),
        "5" => ("#bf5af2", "#af52de"),
        "6" => ("#ff375f", "#ff2d55"),
        _ => return None,
    })
}

#[allow(dead_code)]
fn gnome_accent(name: &str) -> Option<&'static str> {
    Some(match name {
        "blue" => "#3584e4",
        "teal" => "#2190a4",
        "green" => "#3a944a",
        "yellow" => "#c88800",
        "orange" => "#ed5b00",
        "red" => "#e62d42",
        "pink" => "#d56199",
        "purple" => "#9141ac",
        "slate" => "#6f8396",
        _ => return None,
    })
}

/// The system color settings. On error: light mode and the theme's own accent color.
pub fn appearance() -> Appearance {
    #[cfg(target_os = "macos")]
    {
        let (ok, out) = run_quiet("defaults", &["read", "-g", "AppleInterfaceStyle"]);
        let dark = ok && out.to_lowercase().contains("dark");
        let (ok, out) = run_quiet("defaults", &["read", "-g", "AppleAccentColor"]);
        let accent = if ok { mac_accent(&out) } else { None }
            .map(|(d, l)| if dark { d } else { l }.to_string());
        Appearance { mode: if dark { "dark" } else { "light" }.into(), accent }
    }
    #[cfg(windows)]
    {
        use winreg::RegKey;
        use winreg::enums::HKEY_CURRENT_USER;
        let hkcu = RegKey::predef(HKEY_CURRENT_USER);
        let mut mode = "light";
        if let Ok(k) =
            hkcu.open_subkey(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
        {
            if let Ok(v) = k.get_value::<u32, _>("AppsUseLightTheme") {
                mode = if v != 0 { "light" } else { "dark" };
            }
        }
        let accent = hkcu
            .open_subkey(r"Software\Microsoft\Windows\DWM")
            .and_then(|k| k.get_value::<u32, _>("AccentColor"))
            .ok()
            .map(|v| {
                // ABGR order
                format!("#{:02x}{:02x}{:02x}", v & 0xff, (v >> 8) & 0xff, (v >> 16) & 0xff)
            });
        return Appearance { mode: mode.into(), accent };
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let gs = |key: &str| run_quiet("gsettings", &["get", "org.gnome.desktop.interface", key]);
        let (ok, scheme) = gs("color-scheme");
        let dark = if ok && scheme.contains("dark") {
            true
        } else if ok {
            let (ok, theme) = gs("gtk-theme");
            ok && theme.to_lowercase().contains("dark")
        } else {
            false
        };
        let (ok, acc) = gs("accent-color");
        let accent = if ok {
            gnome_accent(acc.trim_matches(|c| c == '\'' || c == '"')).map(String::from)
        } else {
            None
        };
        Appearance { mode: if dark { "dark" } else { "light" }.into(), accent }
    }
}

/// The system language: hu, de or en (English for any other language).
pub fn system_language() -> String {
    let mut codes: Vec<String> = Vec::new();
    // on Mac and Windows the system UI language comes first
    if cfg!(any(target_os = "macos", windows)) {
        codes.extend(sys_locale::get_locales());
    }
    for var in ["LANGUAGE", "LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(v) = std::env::var(var) {
            codes.extend(v.split(':').map(String::from));
        }
    }
    codes.extend(sys_locale::get_locale());
    pick_language(&codes)
}

fn pick_language(codes: &[String]) -> String {
    for code in codes {
        let code = code.trim().to_lowercase();
        if code.is_empty() || code == "c" || code == "posix" {
            continue;
        }
        if code.starts_with("c.") || code.starts_with("posix") {
            continue;
        }
        let two: String = code.chars().take(2).collect();
        return if ["hu", "en", "de"].contains(&two.as_str()) { two } else { "en".into() };
    }
    "en".into()
}

/// Short sound when downloads finish: a system sound on Mac, the notification sound on Windows, the
/// usual notification sound on Linux if available. false if it failed (the UI then does nothing).
pub fn play_done_sound() -> bool {
    #[cfg(target_os = "macos")]
    {
        let sound = "/System/Library/Sounds/Glass.aiff";
        if std::path::Path::new(sound).exists() {
            return quiet_command("afplay").arg(sound).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok();
        }
        false
    }
    #[cfg(windows)]
    {
        // SAFETY: MessageBeep only requests a system sound, it gets no pointer
        unsafe {
            windows_sys::Win32::System::Diagnostics::Debug::MessageBeep(
                windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK,
            ) != 0
        }
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let sound = "/usr/share/sounds/freedesktop/stereo/complete.oga";
        if std::path::Path::new(sound).exists() {
            return quiet_command("paplay").arg(sound).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok();
        }
        false
    }
}

/// Free space on the disk of the folder (bytes), or None if unavailable.
pub fn disk_free(path: &std::path::Path) -> Option<u64> {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let c = std::ffi::CString::new(path.as_os_str().as_bytes()).ok()?;
        // SAFETY: statvfs reads the given (valid, null-terminated) path and writes into our own
        // struct
        let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
        if unsafe { libc::statvfs(c.as_ptr(), &mut st) } != 0 {
            return None;
        }
        #[allow(clippy::unnecessary_cast)]
        return Some(st.f_bavail as u64 * st.f_frsize as u64);
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        let mut free: u64 = 0;
        // SAFETY: the function reads the given path and writes into the free variable
        let ok = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut())
        };
        return (ok != 0).then_some(free);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A large output (more than the pipe's 64 kB) does not block the program, and the time limit
    /// stops a run that takes too long.
    #[cfg(unix)]
    #[test]
    fn idokorlatos_futtatas() {
        let mut big = Command::new("head");
        big.args(["-c", "1000000", "/dev/zero"]);
        let out = output_with_timeout(&mut big, Duration::from_secs(10)).unwrap();
        assert_eq!(out.len(), 1_000_000);
        let start = Instant::now();
        let mut slow = Command::new("sleep");
        slow.arg("10");
        assert!(output_with_timeout(&mut slow, Duration::from_millis(300)).is_none());
        assert!(start.elapsed() < Duration::from_secs(3));
        let mut missing = Command::new("nincs-ilyen-program-xyz");
        assert!(output_with_timeout(&mut missing, Duration::from_secs(1)).is_none());
    }

    #[test]
    fn hibas_utf8_sorok() {
        // a cp1252 "é" (0xE9) in the second line: reading does not stop after it
        let data: &[u8] = b"elso\r\nSz\xe9p\nharmadik";
        let lines: Vec<String> = lossy_lines(data).collect();
        assert_eq!(lines, vec!["elso", "Sz\u{FFFD}p", "harmadik"]);
    }

    fn v(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn nyelv_valasztas() {
        assert_eq!(pick_language(&v(&["hu-HU", "en-US"])), "hu");
        assert_eq!(pick_language(&v(&["", "C.UTF-8", "de_DE.UTF-8"])), "de");
        assert_eq!(pick_language(&v(&["fr-FR", "hu"])), "en"); // the first real language wins
        assert_eq!(pick_language(&v(&[])), "en");
    }
}
