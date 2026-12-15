# Vid-Ripper

(HUN below)

A simple video and music downloader for Mac, Windows and Linux. Paste a link, pick the
quality, and the app does the rest. Built on [yt-dlp](https://github.com/yt-dlp/yt-dlp),
[FFmpeg](https://ffmpeg.org) and [mpv](https://mpv.io), with an interface in English,
Hungarian and German.

Since version 6.0 the app is a full rewrite in Rust ([Tauri 2](https://tauri.app) and Svelte). Settings,
history and the password of the earlier Python version carry over.

[Magyar leírás lent](#magyarul)

![Downloader](docs/downloader.png)

## Features

- Downloads from YouTube and hundreds of other sites, up to 4K and HDR
- Save music as mp3 in the quality you choose
- Playlists and whole channels, picking only the videos you want
- Record live streams, even from the beginning (YouTube)
- Download just a selected part of a video
- Subtitles
- Cut sponsored segments from YouTube videos ([SponsorBlock](https://sponsor.ajay.app)), optionally with a short fade
- Cover image, title and chapters embedded in the files
- Several downloads at once with a queue, and an optional speed limit
- Several videos on the Downloader at once, with a common quality
- Merge videos into one file, while downloading or later from the Library: each video becomes a chapter, with an optional fade between them
- Watch videos online without downloading them, in mpv
- Searchable, sortable history that can be locked with a password
- Add videos and music already on your computer to the Library, and find moved videos again
- Warning when a link was already downloaded
- Quick search menu (Cmd/Ctrl+K)
- Four themes, dark and light mode
- Built-in yt-dlp and deno updater, so sites keep working without a new app version
- A notice in the app when a new release is available

| Library | Settings |
|---|---|
| ![Library](docs/library.png) | ![Settings](docs/settings.png) |

## Download

Get the latest version from the [Releases page](../../releases/latest).

**Mac** (Apple Silicon, macOS 15 or newer)
1. Download `Vid-Ripper-…-Mac.dmg` (or `-Mac.zip`) and `install_mac.sh` into your Downloads folder.
2. Open Terminal and run `bash ~/Downloads/install_mac.sh`. It copies the app to
   Applications and removes the quarantine flag, so macOS lets the unsigned app start.
   If you already dragged the app to Applications from the dmg, run it anyway.

FFmpeg and mpv are included, nothing else needs to be installed.

**Windows** (64-bit)
- `Vid-Ripper-…-Windows-Setup.exe` installs the app, or
- `Vid-Ripper-…-Windows-portable.zip` can be extracted anywhere, even to a USB drive; start `Vid-Ripper.exe`.

FFmpeg and mpv are included. The app is not signed, so SmartScreen may warn you the first
time: click *More info*, then *Run anyway*. Settings and history are kept in a hidden
`adatok` folder next to the exe.

**Linux** (x86_64)
1. Download `Vid-Ripper-…-Linux-x86_64.tar.gz` and extract it.
2. Start the `.AppImage` file. FFmpeg and mpv are included (a system mpv is used if there is one).

## Build from source

Needed: [Node.js](https://nodejs.org) 22, [Rust](https://rustup.rs), and the
[Tauri prerequisites](https://tauri.app/start/prerequisites/) of your system.

```
npm ci
node scripts/fetch-tools.mjs   # downloads yt-dlp, deno, ffmpeg and mpv
npm run tauri dev              # start for development
npx tauri build                # build the package
```

On a Mac, run `brew install ffmpeg mpv dylibbundler` first: `fetch-tools.mjs` copies FFmpeg
and mpv with their libraries from [Homebrew](https://brew.sh) into the app.

Tests: `npm test`, `npm run check` and `cd src-tauri && cargo test`.

## Notes

- Please respect the terms of the sites you download from and the rights of the
  creators. Download only what you are allowed to.
- Settings, history and the log file (`vid-ripper.log`) are stored on your own computer only.
  The app connects to the sites you download from, to GitHub (yt-dlp, deno and app updates)
  and, for YouTube videos, to SponsorBlock (only a short hash of the video ID is sent).
- If something goes wrong, please open an issue and attach `vid-ripper.log`. On Mac it is in
  `~/Library/Application Support/Vid-Ripper`, on Windows in the `adatok` folder, on Linux
  in `~/.config/vid-ripper`.

## License

Vid-Ripper is released under the [MIT License](LICENSE). The packages also contain
third-party software (yt-dlp, deno, FFmpeg, mpv and others) under their own licenses; see
[THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

If you like the app, you can support it on [Ko-fi](https://ko-fi.com/twosix989).

---

## Magyarul

Egyszerű videó- és zeneletöltő Macre, Windowsra és Linuxra. Bemásolod a linket,
kiválasztod a minőséget, a többit az app intézi. A háttérben a
[yt-dlp](https://github.com/yt-dlp/yt-dlp), az [FFmpeg](https://ffmpeg.org) és az
[mpv](https://mpv.io) dolgozik, a felület magyarul, angolul és németül is elérhető.

A 6.0 változattól Rustban újraírt app ([Tauri 2](https://tauri.app) és Svelte). A korábbi
Python változat beállításai, előzményei és jelszava átjönnek.

### Mit tud?

- Letöltés YouTube-ról és több száz más oldalról, akár 4K-ban és HDR-ben
- Zene mentése mp3-ba, választható minőségben
- Lejátszási listák és teljes csatornák, csak a kiválasztott videókkal
- Élő adások felvétele, YouTube-on akár az adás elejétől
- Egy videónak csak a kijelölt része is letölthető
- Feliratok
- Szponzorált részek kivágása YouTube videókból ([SponsorBlock](https://sponsor.ajay.app)), akár rövid áttűnéssel
- Borítókép, cím és fejezetek a letöltött fájlokban
- Egyszerre több letöltés várakozási sorral, igény szerint sebességkorláttal
- Több videó egyszerre a Letöltőn, közös minőséggel
- Videók összefűzése egy fájlba, már letöltéskor vagy később a Könyvtárból: minden videó egy fejezet, a videók között választható elsötétüléssel
- Videók megnézése letöltés nélkül, az mpv-ben
- Kereshető, rendezhető előzmények, jelszavas védelemmel
- A gépen lévő videók és zenék is a Könyvtárba tehetők, és az áthelyezett videók újra megtalálhatók
- Figyelmeztetés a már letöltött linkekre
- Gyors keresőmenü (Cmd/Ctrl+K)
- Négy téma, sötét és világos módban
- Beépített yt-dlp és deno frissítés, így az oldalak új app nélkül is működnek tovább
- Az app szól, ha új változat jelent meg

### Letöltés és telepítés

A legfrissebb változat a [Releases oldalon](../../releases/latest) van.

**Mac** (Apple Silicon, macOS 15 vagy újabb)
1. Töltsd le a `Vid-Ripper-…-Mac.dmg` (vagy `-Mac.zip`) és az `install_mac.sh` fájlt a Letöltések mappába.
2. A Terminálban futtasd: `bash ~/Downloads/install_mac.sh`. Ez bemásolja az appot az
   Alkalmazások közé, és leveszi róla a karantén jelölést, így a macOS elindítja az
   aláírás nélküli appot. Ha az appot már áthúztad a dmg-ből, akkor is futtasd le.

Az FFmpeg és az mpv benne van, mást nem kell telepíteni.

**Windows** (64 bites)
- A `Vid-Ripper-…-Windows-Setup.exe` telepíti az appot, vagy
- a `Vid-Ripper-…-Windows-portable.zip` bárhová kicsomagolható, akár pendrive-ra is; indítsd a `Vid-Ripper.exe`-t.

Az FFmpeg és az mpv benne van. Az app nincs aláírva, ezért első indításkor a SmartScreen
figyelmeztethet: kattints a *További információ*, majd a *Futtatás mindenképpen* gombra. A
beállítások és az előzmények az exe melletti rejtett `adatok` mappában vannak.

**Linux** (x86_64)
1. Töltsd le a `Vid-Ripper-…-Linux-x86_64.tar.gz` fájlt, és csomagold ki.
2. Indítsd az `.AppImage` fájlt. Az FFmpeg és az mpv benne van (ha van a rendszerben mpv, azt használja).

### Megjegyzések

- Tartsd tiszteletben a letöltési oldalak szabályait és az alkotók jogait. Csak azt
  töltsd le, amihez jogod van.
- A beállítások, az előzmények és a naplófájl (`vid-ripper.log`) csak a saját gépeden
  vannak. Az app a letöltési oldalakhoz, a GitHubhoz (yt-dlp, deno és app frissítések) és
  YouTube videóknál a SponsorBlockhoz kapcsolódik (ide csak a videó azonosítójának rövid
  hash-e megy).
- Ha valami nem működik, nyiss egy issue-t, és csatold a `vid-ripper.log` fájlt. Macen a
  `~/Library/Application Support/Vid-Ripper`, Windowson az `adatok`, Linuxon a
  `~/.config/vid-ripper` mappában van.

### Licenc

A Vid-Ripper MIT licenccel érhető el ([LICENSE](LICENSE)). A csomagokban lévő más
programok (yt-dlp, deno, FFmpeg, mpv és mások) a saját licencük alatt állnak, lásd
[THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).

Ha tetszik az app, a [Ko-fi](https://ko-fi.com/twosix989) oldalon támogathatod.
