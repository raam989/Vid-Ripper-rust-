//! Browsers for cookies (Settings: Use browser cookies).
//!
//! yt-dlp knows these by name: brave, chrome, chromium, edge, firefox, opera, safari, vivaldi,
//! whale. For other browsers yt-dlp gets the name of a related browser plus the profile folder
//! (`firefox:<folder>`, `opera:<folder>`): Zen and LibreWolf use the Firefox engine, Opera GX uses
//! Opera's.
//!
//! A browser counts as installed if its data folder exists (the same folder where yt-dlp looks for
//! cookies, see yt_dlp/cookies.py). So the list only shows browsers whose cookies can really be
//! used.
//!
//! Not possible: DuckDuckGo (yt-dlp cannot read its cookies) and Arc (on Mac its cookies use a
//! different key than yt-dlp expects for Chrome-like browsers).

use std::path::PathBuf;

/// Where a browser keeps its data. The first existing folder wins.
enum Root {
    /// Windows: %LOCALAPPDATA%
    Local(&'static str),
    /// Windows: %APPDATA%
    Roaming(&'static str),
    /// Mac: ~/Library/Application Support
    Support(&'static str),
    /// Linux: $XDG_CONFIG_HOME or ~/.config
    Config(&'static str),
    /// relative to the home folder (Linux: ~/.mozilla/firefox, Mac: ~/Library/Cookies ...)
    Home(&'static str),
}

struct Browser {
    /// the value stored in settings.json (the old ones match the Python version)
    key: &'static str,
    /// the yt-dlp browser name; with `with_path`, followed by ":" and the data folder
    ytdlp: &'static str,
    with_path: bool,
    roots: &'static [Root],
}

use Root::*;

const BROWSERS: &[Browser] = &[
    Browser { key: "safari", ytdlp: "safari", with_path: false,
        roots: &[Home("Library/Cookies"), Home("Library/Containers/com.apple.Safari/Data/Library/Cookies")] },
    Browser { key: "chrome", ytdlp: "chrome", with_path: false,
        roots: &[Local(r"Google\Chrome\User Data"), Support("Google/Chrome"), Config("google-chrome")] },
    Browser { key: "firefox", ytdlp: "firefox", with_path: false,
        roots: &[
            Roaming(r"Mozilla\Firefox\Profiles"),
            Local(r"Packages\Mozilla.Firefox_n80bbvh6b1yt2\LocalCache\Roaming\Mozilla\Firefox\Profiles"),
            Support("Firefox/Profiles"),
            Config("mozilla/firefox"),
            Home(".mozilla/firefox"),
            Home(".var/app/org.mozilla.firefox/config/mozilla/firefox"),
            Home(".var/app/org.mozilla.firefox/.mozilla/firefox"),
            Home("snap/firefox/common/.mozilla/firefox"),
        ] },
    Browser { key: "edge", ytdlp: "edge", with_path: false,
        roots: &[Local(r"Microsoft\Edge\User Data"), Support("Microsoft Edge"), Config("microsoft-edge")] },
    Browser { key: "brave", ytdlp: "brave", with_path: false,
        roots: &[Local(r"BraveSoftware\Brave-Browser\User Data"), Support("BraveSoftware/Brave-Browser"),
                 Config("BraveSoftware/Brave-Browser")] },
    Browser { key: "opera", ytdlp: "opera", with_path: false,
        roots: &[Roaming(r"Opera Software\Opera Stable"), Support("com.operasoftware.Opera"), Config("opera")] },
    // on Mac the Opera GX cookie key may differ from Opera's, so Windows only
    Browser { key: "operagx", ytdlp: "opera", with_path: true,
        roots: &[Roaming(r"Opera Software\Opera GX Stable")] },
    Browser { key: "vivaldi", ytdlp: "vivaldi", with_path: false,
        roots: &[Local(r"Vivaldi\User Data"), Support("Vivaldi"), Config("vivaldi")] },
    Browser { key: "chromium", ytdlp: "chromium", with_path: false,
        roots: &[Local(r"Chromium\User Data"), Support("Chromium"), Config("chromium")] },
    Browser { key: "zen", ytdlp: "firefox", with_path: true,
        roots: &[Roaming(r"zen\Profiles"), Support("zen/Profiles"), Home(".zen"),
                 Home(".var/app/app.zen_browser.zen/.zen")] },
    Browser { key: "librewolf", ytdlp: "firefox", with_path: true,
        roots: &[Roaming(r"librewolf\Profiles"), Support("librewolf/Profiles"), Home(".librewolf"),
                 Home(".var/app/io.gitlab.librewolf-community/.librewolf")] },
    Browser { key: "whale", ytdlp: "whale", with_path: false,
        roots: &[Local(r"Naver\Naver Whale\User Data"), Support("Naver/Whale"), Config("naver-whale")] },
];

/// A data folder on this system (None if this kind of folder does not exist here).
fn resolve(root: &Root) -> Option<PathBuf> {
    let home = crate::paths::home();
    let env = |name: &str| std::env::var_os(name).map(PathBuf::from);
    match root {
        Local(p) if cfg!(windows) => env("LOCALAPPDATA").map(|b| b.join(p)),
        Roaming(p) if cfg!(windows) => env("APPDATA").map(|b| b.join(p)),
        Support(p) if cfg!(target_os = "macos") => Some(home.join("Library/Application Support").join(p)),
        Config(p) if cfg!(target_os = "linux") => {
            Some(env("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config")).join(p))
        }
        // Safari only exists on Mac, the other home folders only make sense on Linux
        Home(p) if p.starts_with("Library/") => cfg!(target_os = "macos").then(|| home.join(p)),
        Home(p) if cfg!(target_os = "linux") => Some(home.join(p)),
        _ => None,
    }
}

/// The browser's data folder if it is installed (Safari always exists on Mac).
fn data_dir(b: &Browser) -> Option<PathBuf> {
    let dirs: Vec<PathBuf> = b.roots.iter().filter_map(resolve).collect();
    if b.key == "safari" {
        return dirs.into_iter().next(); // Safari is always there on Mac, even if the cookie file is missing
    }
    dirs.into_iter().find(|d| d.is_dir())
}

/// All valid setting values on this system (including "Nincs" = none). A saved value stays valid
/// even if the browser is missing right now (it may be reinstalled later).
pub fn known() -> Vec<&'static str> {
    BROWSERS
        .iter()
        .filter(|b| b.roots.iter().any(|r| resolve(r).is_some()))
        .map(|b| b.key)
        .chain(["Nincs"])
        .collect()
}

/// Keys of the browsers found on this computer, for the Settings list (the UI provides the names,
/// see format.ts `browserLabel`).
pub fn installed() -> Vec<&'static str> {
    BROWSERS.iter().filter(|b| data_dir(b).is_some()).map(|b| b.key).collect()
}

/// The value for --cookies-from-browser. None if no browser is set, or the data folder of a browser
/// that needs one is not found.
pub fn ytdlp_spec(key: &str) -> Option<String> {
    let b = BROWSERS.iter().find(|b| b.key == key)?;
    if !b.with_path {
        return Some(b.ytdlp.to_string());
    }
    let dir = data_dir(b)?;
    Some(format!("{}:{}", b.ytdlp, dir.to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bongeszok() {
        let known = known();
        assert!(known.contains(&"chrome") && known.contains(&"firefox") && known.contains(&"Nincs"));
        assert_eq!(known.contains(&"safari"), cfg!(target_os = "macos"));
        assert_eq!(known.contains(&"operagx"), cfg!(windows));
        // a browser known by name works without a folder, an unknown one does not
        assert_eq!(ytdlp_spec("vivaldi").as_deref(), Some("vivaldi"));
        assert_eq!(ytdlp_spec("Nincs"), None);
        assert_eq!(ytdlp_spec("valami"), None);
        // every installed browser is a valid value and has a yt-dlp value
        for key in installed() {
            assert!(known.contains(&key));
            assert!(ytdlp_spec(key).is_some());
        }
    }
}
