//! Shared app state and a few small helpers.
//!
//! The Mutex is needed because commands can run on several threads: only one thread at a time may
//! touch e.g. the settings. Atomic types can be written safely without a lock.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize};

use serde_json::Value;

use crate::settings::{self, Settings};
use crate::{history, paths, ytdlp};

pub struct AppState {
    pub settings: Mutex<Settings>,
    /// UI language (decided at startup; changing it needs a restart)
    pub language: String,
    /// running yt-dlp and ffmpeg processes (for cancel and quit)
    pub running: ytdlp::Running,
    /// the downloads running now: id -> (folder, file name), so two downloads do not get the same
    /// name
    pub taken: Mutex<HashMap<String, (String, String)>>,
    /// number of unfinished (running or waiting) downloads, reported by the UI
    pub unfinished: AtomicUsize,
    /// number of running merges (we ask before quitting because of these too)
    pub merging: AtomicUsize,
    /// the user confirmed quitting (even with running downloads)
    pub quit_ok: AtomicBool,
    /// the history (history.json), newest first
    pub history: Mutex<Vec<Value>>,
    /// files already probed for their duration (once per run)
    pub probed: Mutex<HashSet<String>>,
}

impl AppState {
    pub fn new(settings: Settings, language: String, history: Vec<Value>) -> Self {
        AppState {
            settings: Mutex::new(settings),
            language,
            running: ytdlp::Running::default(),
            taken: Mutex::default(),
            unfinished: AtomicUsize::new(0),
            merging: AtomicUsize::new(0),
            quit_ok: AtomicBool::new(false),
            history: Mutex::new(history),
            probed: Mutex::default(),
        }
    }

    /// A text setting (or the default if missing).
    pub fn setting_str(&self, key: &str, default: &str) -> String {
        let s = self.settings.lock().unwrap();
        s.get(key).and_then(Value::as_str).unwrap_or(default).to_string()
    }

    /// History size: None = unlimited.
    pub fn history_cap(&self) -> Option<usize> {
        let s = self.settings.lock().unwrap();
        history::history_cap(s.get("history_limit").unwrap_or(&Value::Null))
    }

    /// Change some keys: merge, validate (invalid values fall back to the default), save. Returns
    /// the full validated settings.
    pub fn update_settings(&self, patch: Settings) -> Settings {
        let mut current = self.settings.lock().unwrap();
        let mut merged = current.clone();
        merged.extend(patch);
        let folder = paths::default_download_folder().to_string_lossy().into_owned();
        *current = settings::sanitize(&Value::Object(merged), &folder);
        settings::save(&current);
        current.clone()
    }
}
