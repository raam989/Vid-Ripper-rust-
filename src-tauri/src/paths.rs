//! Data folder and log.
//!
//! The developer build gets its own folder ("Vid-Ripper Rust Dev"), so it never touches the data of
//! the Python version or the released Rust version. The released build uses the Python version's
//! folder, so everything carries over (settings, history, password, queue).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;

use crate::{APP_VERSION, IS_DEV};

pub const LOG_NAME: &str = "vid-ripper.log";
const LOG_MAX_BYTES: u64 = 200_000;

pub fn home() -> PathBuf {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

/// The exe folder (on Windows the portable build keeps its "adatok" (data) folder here).
#[allow(dead_code)]
pub fn app_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."))
}

/// Settings, history, thumbnails and the log go here. The VIDRIPPER_DATA_DIR (or the old
/// PHDL_DATA_DIR) environment variable overrides it.
pub fn app_data_dir() -> PathBuf {
    data_dir_from_env(|var| std::env::var_os(var)).unwrap_or_else(default_data_dir)
}

/// Data folder from environment variables (tests pass their own `get`, so they do not have to
/// change the real environment shared by parallel tests).
fn data_dir_from_env(get: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    ["VIDRIPPER_DATA_DIR", "PHDL_DATA_DIR"]
        .iter()
        .find_map(|var| get(var).filter(|v| !v.is_empty()).map(PathBuf::from))
}

fn default_data_dir() -> PathBuf {
    let name = if IS_DEV { "Vid-Ripper Rust Dev" } else { "Vid-Ripper" };
    if cfg!(target_os = "macos") {
        return home().join("Library").join("Application Support").join(name);
    }
    if cfg!(windows) {
        // the release build is portable: the hidden "adatok" folder next to the exe
        if !cfg!(debug_assertions) {
            return app_dir().join("adatok");
        }
        let base = std::env::var_os("APPDATA").map(PathBuf::from).unwrap_or_else(home);
        return base.join(name);
    }
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".config"));
    base.join(if IS_DEV { "vid-ripper-rust-dev" } else { "vid-ripper" })
}

/// The system Downloads folder (the Python version also defaults to ~/Downloads).
pub fn default_download_folder() -> PathBuf {
    home().join("Downloads")
}

/// Log an unexpected error to the data folder. Never fails and never stops anything.
pub fn log_error(place: &str, message: &str) {
    log_to(&app_data_dir(), place, message);
}

fn log_to(dir: &std::path::Path, place: &str, message: &str) {
    let path = dir.join(LOG_NAME);
    let _ = fs::create_dir_all(dir);
    if fs::metadata(&path).map(|m| m.len() > LOG_MAX_BYTES).unwrap_or(false) {
        let _ = fs::rename(&path, dir.join(format!("{LOG_NAME}.old")));
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        let now = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
        let _ = writeln!(f, "{now} {APP_VERSION} {place}: {message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::ffi::OsString;

    #[test]
    fn adatmappa_kornyezeti_valtozobol() {
        // Python test: test_old_data_dir_env_still_works
        let env = |pairs: &[(&str, &str)]| {
            let map: HashMap<String, OsString> =
                pairs.iter().map(|(k, v)| (k.to_string(), OsString::from(v))).collect();
            data_dir_from_env(move |k| map.get(k).cloned())
        };
        assert_eq!(env(&[]), None);
        assert_eq!(env(&[("PHDL_DATA_DIR", "/regi/hely")]), Some(PathBuf::from("/regi/hely")));
        assert_eq!(
            env(&[("PHDL_DATA_DIR", "/regi/hely"), ("VIDRIPPER_DATA_DIR", "/uj/hely")]),
            Some(PathBuf::from("/uj/hely"))
        );
        assert_eq!(env(&[("VIDRIPPER_DATA_DIR", "")]), None);
    }

    #[test]
    fn naplo() {
        // Python test: test_log_uses_new_name; a log that is too big becomes .old
        let dir = tempfile::tempdir().unwrap();
        log_to(dir.path(), "teszt", "ValueError: hiba");
        let text = fs::read_to_string(dir.path().join(LOG_NAME)).unwrap();
        assert!(text.contains(APP_VERSION) && text.contains("teszt: ValueError: hiba"));
        fs::write(dir.path().join(LOG_NAME), vec![b'x'; LOG_MAX_BYTES as usize + 1]).unwrap();
        log_to(dir.path(), "uj", "sor");
        assert!(dir.path().join(format!("{LOG_NAME}.old")).exists());
        let text = fs::read_to_string(dir.path().join(LOG_NAME)).unwrap();
        assert!(text.contains("uj: sor") && !text.contains("xxx"));
    }
}
