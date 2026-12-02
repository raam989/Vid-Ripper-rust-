// Download the external tools next to the app (Tauri "sidecar"), so the finished app runs on its
// own.
// yt-dlp: on every system (from the official GitHub release, checked against SHA2-256SUMS).
// The folder ("onedir") build is used: the single-file one unpacks itself for ~3 s on every start,
//     which slowed down fetching and downloading. The folder goes to src-tauri/binaries/yt-dlp/ and
//     is bundled as a Tauri "resource".
// deno: on every system (yt-dlp needs a JavaScript runtime for YouTube, deno is the recommended
//   one; without it YouTube downloads run in a legacy mode and formats may be missing)
// ffmpeg, ffprobe: on Windows and Linux from ready-made builds (see below); on Mac together with
//   mpv from the build machine's Homebrew (see collectMacMedia).
// mpv: on Windows (shinchiro/mpv-winbuild-cmake, + vulkan-1.dll if missing) and on Linux (the
//   system mpv with its libraries, via linuxdeploy; first: sudo apt install mpv). Both go to
//   src-tauri/binaries/mpv/ (Tauri "resource"). On Mac: the build machine's Homebrew ffmpeg,
//   ffprobe and mpv with their libraries (dylibbundler), in src-tauri/binaries/media/ (Tauri
//   "resource", Contents/Resources/media in the app). First: brew install ffmpeg mpv dylibbundler
// Usage: node scripts/fetch-tools.mjs [--force] [--ytdlp-version=2024.03.10]
// --ytdlp-version: an older yt-dlp release (for testing the updater; default: the latest)
// Files go to src-tauri/binaries/ as <name>-<target-triple>[.exe], as Tauri externalBin expects.
// The GitHub Actions build runs the same script.
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, statSync, writeFileSync, copyFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const outDir = join(root, "src-tauri", "binaries");
const force = process.argv.includes("--force");
const pinned = process.argv.find((a) => a.startsWith("--ytdlp-version="))?.split("=")[1];

const triple = execFileSync("rustc", ["--print", "host-tuple"], { encoding: "utf8" }).trim();
const win = triple.includes("windows");
const mac = triple.includes("apple");
const exe = win ? ".exe" : "";

const YTDLP = pinned
  ? `https://github.com/yt-dlp/yt-dlp/releases/download/${pinned}/`
  : "https://github.com/yt-dlp/yt-dlp/releases/latest/download/";
const ytdlpAsset = mac ? "yt-dlp_macos.zip" : win ? "yt-dlp_win.zip"
  : triple.startsWith("aarch64") ? "yt-dlp_linux_aarch64.zip" : "yt-dlp_linux.zip";

// GitHub downloads sometimes fail temporarily (e.g. HTTP 5xx, 618), so we retry
async function get(url, tries = 4) {
  for (let i = 1; ; i++) {
    try {
      const res = await fetch(url, { headers: { "User-Agent": "vid-ripper-build" } });
      if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
      return Buffer.from(await res.arrayBuffer());
    } catch (e) {
      if (i >= tries) throw e;
      console.log(`újrapróbálás (${i}/${tries - 1}): ${e.message}`);
      await new Promise((r) => setTimeout(r, 5000 * i));
    }
  }
}
const sha256 = (buf) => createHash("sha256").update(buf).digest("hex");

function target(name) {
  return join(outDir, `${name}-${triple}${exe}`);
}

async function fetchYtdlp() {
  const dir = join(outDir, "yt-dlp");
  if (existsSync(join(dir, "VERSION")) && !force && !pinned) return console.log("megvan:", dir);
  console.log("yt-dlp letöltése:", ytdlpAsset);
  const sums = (await get(YTDLP + "SHA2-256SUMS")).toString();
  const want = sums.split("\n").map((l) => l.trim().split(/\s+/)).find((p) => p[1] === ytdlpAsset)?.[0];
  if (!want) throw new Error("a SHA2-256SUMS nem tartalmazza: " + ytdlpAsset);
  const data = await get(YTDLP + ytdlpAsset);
  if (sha256(data) !== want) throw new Error("yt-dlp: hibás ellenőrzőösszeg");
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  const zip = join(outDir, "yt-dlp.zip");
  writeFileSync(zip, data);
  try {
    // on Mac and Windows the built-in tar also unpacks zip, GNU tar on Linux does not: use unzip
    // there
    if (!mac && !win) execFileSync("unzip", ["-q", zip, "-d", dir], { stdio: "inherit" });
    else execFileSync("tar", ["-xf", zip, "-C", dir], { stdio: "inherit" });
  } finally {
    rmSync(zip, { force: true });
  }
  // the executable is always called yt-dlp(.exe), so the app looks in one place
  const exeName = readdirSync(dir).find((n) => /^yt-dlp/.test(n) && statSync(join(dir, n)).isFile());
  if (!exeName) throw new Error("nincs yt-dlp a csomagban");
  if (exeName !== "yt-dlp" + exe) renameSync(join(dir, exeName), join(dir, "yt-dlp" + exe));
  chmodSync(join(dir, "yt-dlp" + exe), 0o755);
  // the old single-file build is no longer needed
  rmSync(target("yt-dlp"), { force: true });
  const version = execFileSync(join(dir, "yt-dlp" + exe), ["--version"], { encoding: "utf8" }).trim();
  writeFileSync(join(dir, "VERSION"), version + "\n");
  console.log("kész:", dir, version);
}

function findFile(dir, name) {
  for (const entry of readdirSync(dir)) {
    const p = join(dir, entry);
    if (statSync(p).isDirectory()) {
      const found = findFile(p, name);
      if (found) return found;
    } else if (entry === name) return p;
  }
  return null;
}

async function fetchFfmpeg() {
  if (mac) return; // on Mac collectMacMedia gathers it (sharing its libraries with mpv)
  if (["ffmpeg", "ffprobe"].every((n) => existsSync(target(n))) && !force) return console.log("megvan: ffmpeg, ffprobe");
  let url, sumUrl, archive;
  if (win) {
    // gyan.dev "essentials" build
    url = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";
    sumUrl = url + ".sha256";
    archive = "ffmpeg.zip";
  } else {
    // static Linux build (BtbN), independent of system libraries
    const arch = triple.startsWith("aarch64") ? "linuxarm64" : "linux64";
    const name = `ffmpeg-master-latest-${arch}-gpl.tar.xz`;
    url = `https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/${name}`;
    sumUrl = "https://github.com/BtbN/FFmpeg-Builds/releases/download/latest/checksums.sha256";
    archive = name;
  }
  console.log("ffmpeg letöltése:", url);
  const data = await get(url);
  const sums = (await get(sumUrl)).toString();
  const want = win ? sums.trim().split(/\s+/)[0]
    : sums.split("\n").map((l) => l.trim().split(/\s+/)).find((p) => p[1] === archive)?.[0];
  if (!want || sha256(data) !== want.toLowerCase()) throw new Error("ffmpeg: hibás ellenőrzőösszeg");
  const work = mkdtempSync(join(tmpdir(), "vr-ffmpeg-"));
  try {
    writeFileSync(join(work, archive), data);
    // the built-in tar of Windows 10+ also unpacks zip
    execFileSync("tar", ["-xf", archive], { cwd: work, stdio: "inherit" });
    for (const name of ["ffmpeg", "ffprobe"]) {
      const src = findFile(work, name + exe);
      if (!src) throw new Error(`nincs ${name} a csomagban`);
      copyFileSync(src, target(name));
      chmodSync(target(name), 0o755);
      console.log("kész:", target(name));
    }
    // the license must be bundled too (GPL)
    const lic = findFile(work, "LICENSE.txt") || findFile(work, "LICENSE");
    if (lic) copyFileSync(lic, join(outDir, "ffmpeg-LICENSE.txt"));
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

async function fetchDeno() {
  const dest = target("deno");
  if (existsSync(dest) && !force) return console.log("megvan:", dest);
  const base = `https://github.com/denoland/deno/releases/latest/download/deno-${triple}.zip`;
  console.log("deno letöltése:", base);
  const data = await get(base);
  const sumText = (await get(base + ".sha256sum")).toString();
  const want = sumText.match(/[0-9a-fA-F]{64}/)?.[0]?.toLowerCase();
  if (!want || sha256(data) !== want) throw new Error("deno: hibás ellenőrzőösszeg");
  const work = mkdtempSync(join(tmpdir(), "vr-deno-"));
  try {
    writeFileSync(join(work, "deno.zip"), data);
    if (!mac && !win) execFileSync("unzip", ["-q", "deno.zip"], { cwd: work, stdio: "inherit" });
    else execFileSync("tar", ["-xf", "deno.zip"], { cwd: work, stdio: "inherit" });
    copyFileSync(join(work, "deno" + exe), dest);
    chmodSync(dest, 0o755);
    console.log("kész:", dest);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

// for the GitHub API: in the build the GITHUB_TOKEN gives a higher rate limit
function apiHeaders() {
  const token = process.env.GH_TOKEN || process.env.GITHUB_TOKEN;
  return { "User-Agent": "vid-ripper-build", ...(token ? { Authorization: `Bearer ${token}` } : {}) };
}

async function fetchMpv() {
  if (mac) return collectMacMedia();
  const dir = join(outDir, "mpv");
  if (existsSync(dir) && !force) return console.log("megvan:", dir);
  rmSync(dir, { recursive: true, force: true });
  if (win) return fetchMpvWindows(dir);
  return collectMpvLinux(dir);
}

async function fetchMpvWindows(dir) {
  // the x86_64 asset of the latest release (the "-v3" variant only runs on newer CPUs)
  const res = await fetch("https://api.github.com/repos/shinchiro/mpv-winbuild-cmake/releases/latest", { headers: apiHeaders() });
  if (!res.ok) throw new Error(`mpv kiadás: HTTP ${res.status}`);
  const rel = await res.json();
  const asset = rel.assets.find((a) => /^mpv-x86_64-\d{8}-git-.*\.7z$/.test(a.name));
  if (!asset) throw new Error("nincs mpv-x86_64 csomag a kiadásban");
  console.log("mpv letöltése:", asset.name);
  const data = await get(asset.browser_download_url);
  // GitHub also reports the SHA-256 of uploaded assets ("digest")
  const want = asset.digest?.replace(/^sha256:/, "");
  if (want && sha256(data) !== want.toLowerCase()) throw new Error("mpv: hibás ellenőrzőösszeg");
  if (!want) console.log("figyelem: az mpv csomaghoz nincs ellenőrzőösszeg");
  const work = mkdtempSync(join(tmpdir(), "vr-mpv-"));
  try {
    writeFileSync(join(work, "mpv.7z"), data);
    // the tar of Windows 10+ (libarchive) also unpacks 7z; if not, 7-Zip
    try {
      execFileSync("tar", ["-xf", "mpv.7z"], { cwd: work, stdio: "inherit" });
    } catch {
      execFileSync("7z", ["x", "-y", "mpv.7z"], { cwd: work, stdio: "inherit" });
    }
    const exePath = findFile(work, "mpv.exe");
    if (!exePath) throw new Error("nincs mpv.exe a csomagban");
    mkdirSync(dir, { recursive: true });
    const src = dirname(exePath);
    for (const f of readdirSync(src)) {
      if (f.toLowerCase() === "mpv.exe" || f.toLowerCase().endsWith(".dll")) copyFileSync(join(src, f), join(dir, f));
    }
    // mpv also looks for vulkan-1.dll at startup, which many Windows systems lack
    if (!existsSync(join(dir, "vulkan-1.dll"))) {
      const sys = join(process.env.SystemRoot || "C:\\Windows", "System32", "vulkan-1.dll");
      if (existsSync(sys)) {
        copyFileSync(sys, join(dir, "vulkan-1.dll"));
        console.log("vulkan-1.dll hozzáadva:", sys);
      } else console.log("figyelem: nincs vulkan-1.dll, az mpv egyes gépeken nem indul el");
    }
    console.log("kész:", dir, readdirSync(dir).join(", "));
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

async function collectMpvLinux(dir) {
  let mpv;
  try {
    mpv = execFileSync("sh", ["-c", "command -v mpv"], { encoding: "utf8" }).trim();
  } catch {
    throw new Error("Linuxon a gépre telepített mpv kell a csomagoláshoz: sudo apt install mpv");
  }
  const arch = triple.startsWith("aarch64") ? "aarch64" : "x86_64";
  const work = mkdtempSync(join(tmpdir(), "vr-mpv-"));
  try {
    const tool = join(work, "linuxdeploy");
    writeFileSync(tool, await get(`https://github.com/linuxdeploy/linuxdeploy/releases/download/continuous/linuxdeploy-${arch}.AppImage`));
    chmodSync(tool, 0o755);
    // mpv and its libraries go into an AppDir (linuxdeploy writes into the executable where to find
    // them: $ORIGIN/../lib), so it starts regardless of the system libraries
    execFileSync(tool, ["--appdir", join(work, "appdir"), "--executable", mpv],
      { stdio: "inherit", env: { ...process.env, APPIMAGE_EXTRACT_AND_RUN: "1", NO_STRIP: "true" } });
    const usr = join(work, "appdir", "usr");
    mkdirSync(join(dir, "usr", "bin"), { recursive: true });
    copyFileSync(join(usr, "bin", "mpv"), join(dir, "usr", "bin", "mpv"));
    chmodSync(join(dir, "usr", "bin", "mpv"), 0o755);
    cpSync(join(usr, "lib"), join(dir, "usr", "lib"), { recursive: true, verbatimSymlinks: true });
    // the C++ and gcc runtimes come from the system: an older bundled copy would clash with the
    // graphics driver
    for (const f of readdirSync(join(dir, "usr", "lib"))) {
      if (f.startsWith("libstdc++.so") || f.startsWith("libgcc_s.so")) rmSync(join(dir, "usr", "lib", f));
    }
    console.log("kész:", dir, `(${readdirSync(join(dir, "usr", "lib")).length} könyvtár)`);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

// ---------- Mac: ffmpeg, ffprobe, mpv from Homebrew ----------
// There is no reliable ready-made Mac build (mpv has no official Mac package), so they come from
// the build machine's Homebrew, like the apt package on Linux. The three programs go to
// src-tauri/binaries/media/, their libraries (dylib) to media/lib: dylibbundler copies them and
// rewrites their paths (@executable_path/lib/...), so the app runs without Homebrew. ffmpeg and
// mpv share the libav* libraries, which are bundled once. Homebrew builds for the build
// machine's macOS, which sets the minimum supported macOS (see checkMacMinimum).
const MAC_MEDIA = ["ffmpeg", "ffprobe", "mpv"];

function sh(cmd, args) {
  return execFileSync(cmd, args, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
}

// whether the file is Mach-O (program or dylib); the lib folder may hold other files
function isMachO(path) {
  const head = readFileSync(path).subarray(0, 4).toString("hex");
  return ["cffaedfe", "cefaedfe", "cafebabe"].includes(head);
}

function collectMacMedia() {
  const dir = join(outDir, "media");
  if (MAC_MEDIA.every((n) => existsSync(join(dir, n))) && !force) return console.log("megvan:", dir);
  let prefix;
  try {
    prefix = sh("brew", ["--prefix"]).trim();
    sh("sh", ["-c", "command -v dylibbundler"]);
  } catch {
    throw new Error("Macen a csomagoláshoz Homebrew kell, és benne: brew install ffmpeg mpv dylibbundler");
  }
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(join(dir, "lib"), { recursive: true });
  for (const name of MAC_MEDIA) {
    const link = join(prefix, "bin", name);
    if (!existsSync(link)) throw new Error(`nincs ${name} a Homebrew-ban: brew install ffmpeg mpv`);
    copyFileSync(realpathSync(link), join(dir, name));
    chmodSync(join(dir, name), 0o755);
  }
  // dylibbundler copies the dependencies of each program (recursively) to lib; it would ask
  // about a library it cannot find, so its input is empty (it fails instead of waiting)
  const args = ["-b", "-of", "-d", join(dir, "lib"), "-p", "@executable_path/lib/", "-s", join(prefix, "lib")];
  for (const name of MAC_MEDIA) args.push("-x", join(dir, name));
  execFileSync("dylibbundler", args, { stdio: ["ignore", "ignore", "inherit"] });
  addMoltenVk(dir, prefix);
  const files = [...readdirSync(join(dir, "lib")).map((f) => join(dir, "lib", f)), ...MAC_MEDIA.map((n) => join(dir, n))]
    .filter((p) => statSync(p).isFile() && isMachO(p));
  for (const f of files) chmodSync(f, 0o755);
  checkMacSelfContained(files, prefix);
  // rewriting the paths breaks the signature: re-sign (ad hoc), or they do not start on Apple
  // Silicon. Libraries first, then the programs.
  for (const f of files) execFileSync("codesign", ["--force", "--sign", "-", f], { stdio: "ignore" });
  for (const name of MAC_MEDIA) {
    const flag = name === "mpv" ? "--version" : "-version";
    console.log("kész:", name, sh(join(dir, name), [flag]).split("\n")[0]);
  }
  console.log(`kész: ${dir} (${files.length - MAC_MEDIA.length} könyvtár)`);
  checkMacMinimum(files);
  writeMacLicenses(dir, prefix);
}

// The Vulkan driver (MoltenVK): mpv draws (gpu-next) through Vulkan, but the Vulkan loader
// loads the driver at run time from a manifest (icd.json), so dylibbundler does not see it. It
// is copied with its manifest (media/vulkan/MoltenVK_icd.json, with a relative library path);
// the app passes it in VK_DRIVER_FILES when it starts mpv (player.rs).
function addMoltenVk(dir, prefix) {
  const lib = join(prefix, "lib", "libMoltenVK.dylib");
  const icd = join(prefix, "etc", "vulkan", "icd.d", "MoltenVK_icd.json");
  if (!existsSync(lib) || !existsSync(icd)) throw new Error("nincs MoltenVK a Homebrew-ban (az mpv függősége): brew install molten-vk");
  const dest = join(dir, "lib", "libMoltenVK.dylib");
  copyFileSync(realpathSync(lib), dest);
  chmodSync(dest, 0o755);
  sh("install_name_tool", ["-id", "@executable_path/lib/libMoltenVK.dylib", dest]);
  const json = JSON.parse(readFileSync(icd, "utf8"));
  json.ICD.library_path = "../lib/libMoltenVK.dylib";
  mkdirSync(join(dir, "vulkan"), { recursive: true });
  writeFileSync(join(dir, "vulkan", "MoltenVK_icd.json"), JSON.stringify(json, null, 4) + "\n");
}

// No file may refer to Homebrew (or any place that may be missing on the user's Mac): /usr/lib
// and /System are part of macOS, everything else must be inside the package. Search paths
// (LC_RPATH) into Homebrew, and duplicate ones, are removed.
function checkMacSelfContained(files, prefix) {
  const bad = [];
  for (const f of files) {
    const own = f.split("/").pop();
    const deps = sh("otool", ["-L", f]).split("\n").slice(1).map((l) => l.trim().split(" (")[0]).filter(Boolean);
    for (const d of deps) {
      if (d.startsWith("/usr/lib/") || d.startsWith("/System/") || d.startsWith("@executable_path/lib/")) continue;
      if (f.includes("/lib/") && d.split("/").pop() === own) continue; // the library's own id
      bad.push(`${f}: ${d}`);
    }
    const rpaths = [...sh("otool", ["-l", f]).matchAll(/cmd LC_RPATH\n\s+cmdsize \d+\n\s+path (.+?) \(offset/g)].map((m) => m[1]);
    // dylibbundler adds its path once per dependency; dyld aborts on a duplicate path
    // ("duplicate LC_RPATH"), so only one is kept
    const seen = new Set();
    for (const r of rpaths) {
      if (seen.has(r) || r.startsWith(prefix) || r.startsWith("/usr/local") || r.startsWith("/opt/")) {
        sh("install_name_tool", ["-delete_rpath", r, f]);
      } else seen.add(r);
    }
  }
  if (bad.length) throw new Error("a csomagolt programok még a gép könyvtáraira hivatkoznak:\n" + bad.join("\n"));
}

// Homebrew builds for the build machine's macOS; the programs would not start on an older one.
// The highest "minos" (minimum macOS) must not exceed minimumSystemVersion in
// tauri.macos.conf.json; in the GitHub build (CI) this is an error, locally only a warning.
function checkMacMinimum(files) {
  const ver = (v) => v.split(".").map(Number).reduce((a, n, i) => a + n * 1000 ** (2 - i), 0);
  let max = "0";
  for (const f of files) {
    for (const m of sh("otool", ["-l", f]).matchAll(/minos (\d+(?:\.\d+)*)/g)) if (ver(m[1]) > ver(max)) max = m[1];
  }
  const conf = JSON.parse(readFileSync(join(root, "src-tauri", "tauri.macos.conf.json"), "utf8"));
  const min = conf.bundle.macOS.minimumSystemVersion;
  console.log(`a csomagolt programokhoz legalább macOS ${max} kell (az app minimuma: ${min})`);
  if (ver(max) > ver(min)) {
    const msg = `a Homebrew-s programok macOS ${max}-hoz készültek, de az app ${min}-tól ígér működést: a build gép macOS-e (build.yml runs-on) és a minimumSystemVersion egyezzen`;
    if (process.env.CI) throw new Error(msg);
    console.log("figyelem:", msg);
  }
}

// Licenses: the license files of ffmpeg and mpv, and the list of bundled libraries (Homebrew
// package, version, license, homepage). licenses.mjs adds them to the package's licenses.
function writeMacLicenses(dir, prefix) {
  copyFileSync(join(prefix, "opt", "ffmpeg", "LICENSE.md"), join(outDir, "ffmpeg-LICENSE.txt"));
  copyFileSync(join(prefix, "opt", "mpv", "Copyright"), join(outDir, "mpv-LICENSE.txt"));
  // which Homebrew package a library comes from: from its Cellar/<package>/<version>/ path
  const formulae = new Map(); // package -> files
  const add = (formula, file) => formulae.set(formula, [...(formulae.get(formula) || []), file]);
  const formulaOf = (real) => (real.includes("/Cellar/") ? real.split("/Cellar/")[1].split("/")[0] : "(unknown)");
  for (const name of MAC_MEDIA) add(formulaOf(realpathSync(join(prefix, "bin", name))), name);
  const opt = readdirSync(join(prefix, "opt"));
  for (const lib of readdirSync(join(dir, "lib")).sort()) {
    const found = [join(prefix, "lib", lib), ...opt.map((o) => join(prefix, "opt", o, "lib", lib))].find((c) => existsSync(c));
    add(found ? formulaOf(realpathSync(found)) : "(unknown)", "lib/" + lib);
  }
  const known = [...formulae.keys()].filter((f) => !f.startsWith("("));
  const info = JSON.parse(sh("brew", ["info", "--json=v2", ...known])).formulae;
  const lines = [
    "FFmpeg, mpv and their libraries in the Mac package (Contents/Resources/media)",
    "",
    "Built by Homebrew (https://brew.sh) on the build machine and copied into the app.",
    "Each package's page links its source code: https://formulae.brew.sh/formula/<name>",
    "",
    "Homebrew package | Version | License | Homepage | Files",
    "--- | --- | --- | --- | ---",
  ];
  for (const [formula, list] of [...formulae].sort()) {
    const f = info.find((x) => x.name === formula);
    const version = f?.installed?.[0]?.version || f?.versions?.stable || "";
    const license = typeof f?.license === "string" ? f.license : f?.license ? JSON.stringify(f.license) : "see package";
    lines.push(`${formula} | ${version} | ${license} | ${f?.homepage || ""} | ${list.join(", ")}`);
  }
  writeFileSync(join(outDir, "mac-media-libraries.txt"), lines.join("\n") + "\n");
  console.log(`kész: mac-media-libraries.txt (${formulae.size} Homebrew csomag)`);
}

mkdirSync(outDir, { recursive: true });
await fetchYtdlp();
await fetchDeno();
await fetchFfmpeg();
await fetchMpv();
