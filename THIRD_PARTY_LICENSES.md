# Third-party software

Vid-Ripper itself is released under the MIT License (see `LICENSE.txt`). The ready-made
packages on the Releases page also contain the following third-party software, each under
its own license. The license texts are in this `licenses` folder.

## Bundled in every package (Mac, Windows, Linux)

| Component | License | Source |
|---|---|---|
| Tauri and the other Rust libraries compiled into the app | MIT, Apache-2.0, BSD, ISC, Zlib, Unicode-3.0, MPL-2.0 and others; every library with its own license text in `rust-crates.txt` | https://crates.io (each library's page links its source) |
| Svelte, SvelteKit and the Tauri JavaScript API (the app's user interface) | MIT and Apache-2.0; every package with its own license text in `npm-packages.txt` | https://www.npmjs.com |
| yt-dlp (the "onedir" build, with Python, curl_cffi, certifi, websockets and other components) | The Unlicense (public domain); its bundled components are listed with their licenses in `tools/yt-dlp/_internal/THIRD_PARTY_LICENSES.txt` (Mac: inside the app, `Contents/Resources/yt-dlp/_internal/`) | https://github.com/yt-dlp/yt-dlp |
| Deno (the JavaScript runtime yt-dlp uses for YouTube) | MIT (`deno-LICENSE.txt`) | https://github.com/denoland/deno |

## Windows package only

| Component | License | Source |
|---|---|---|
| FFmpeg (ffmpeg.exe, ffprobe.exe), "release essentials" build by gyan.dev | GPL-3.0 (`GPL-3.0.txt`, and `ffmpeg-LICENSE.txt` from the build) | https://www.gyan.dev/ffmpeg/builds/ and https://ffmpeg.org/download.html |
| mpv (mpv.exe and its libraries), build by shinchiro | GPL-2.0 or later (`GPL-2.0.txt`, `GPL-3.0.txt`) | https://github.com/shinchiro/mpv-winbuild-cmake and https://github.com/mpv-player/mpv |
| Vulkan loader (vulkan-1.dll, only when the mpv build needs it) | Apache-2.0 (`Apache-2.0.txt`) | https://github.com/KhronosGroup/Vulkan-Loader |
| d3dcompiler_43.dll (part of the mpv build) | Microsoft DirectX redistributable license | https://www.microsoft.com/download/details.aspx?id=8109 |

The Windows app uses Microsoft Edge WebView2, which is part of Windows and is not bundled.

## Linux package only

| Component | License | Source |
|---|---|---|
| FFmpeg (ffmpeg, ffprobe), static build by BtbN | GPL-3.0 (`GPL-3.0.txt`, and `ffmpeg-LICENSE.txt` from the build) | https://github.com/BtbN/FFmpeg-Builds |
| mpv and its libraries, from Ubuntu 22.04 | GPL-2.0 or later (`GPL-2.0.txt`) | `apt source mpv` on Ubuntu 22.04, or https://packages.ubuntu.com/jammy/mpv |
| WebKitGTK, GTK and the other shared libraries copied into the AppImage by linuxdeploy | LGPL-2.1 or later (`LGPL-2.1.txt`) and their respective licenses, as packaged by Ubuntu 22.04 | https://packages.ubuntu.com/jammy/ |

The Mac package does not contain FFmpeg or mpv. On a Mac they are installed separately,
for example with Homebrew (`brew install ffmpeg mpv`).

FFmpeg, mpv, yt-dlp and Deno run as separate programs; Vid-Ripper only starts them. The
exact source code of the bundled FFmpeg and mpv builds is available from the links above.
If a link stops working, open an issue on this repository and the source will be provided.
