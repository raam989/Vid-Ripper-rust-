// The GitHub release notes (English, then Hungarian): what's new in this version and the
// installation guide for all three systems. The build workflow runs it when it creates the release.
// What's new comes from the app's own list (src/lib/changelog.ts, in Hungarian), the English
// text from the translation (src/lib/i18n/en.json); without an entry for the version that part
// is left out.
// Usage: node scripts/release-notes.mjs <version> <app name> <mac installer> > notes.md
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const [ver, name, inst] = process.argv.slice(2);
if (!ver || !name || !inst) {
  console.error("usage: node scripts/release-notes.mjs <version> <app name> <mac installer>");
  process.exit(1);
}
const prefix = name.replaceAll(" ", "-");

/** The items of the version from changelog.ts (strings in double quotes, JSON rules). */
function items(version) {
  const src = readFileSync(join(root, "src/lib/changelog.ts"), "utf8");
  const esc = version.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  const m = src.match(new RegExp(`version: "${esc}",\\s*items: \\[([\\s\\S]*?)\\]`));
  if (!m) return [];
  return [...m[1].matchAll(/"((?:[^"\\]|\\.)*)"/g)].map((s) => JSON.parse(`"${s[1]}"`));
}

const hu = items(ver);
const en = JSON.parse(readFileSync(join(root, "src/lib/i18n/en.json"), "utf8"));
const list = (texts) => texts.map((t) => `- ${t}`).join("\n");
/** Hungarian "-ban"/"-ben" by the last digit of the version (6.0-ban, 6.1-ben, 6.3-ban). */
const inSuffix = (v) => ("0368".includes(v.at(-1)) ? "ban" : "ben");

const english = [
  ...(hu.length ? [`## What's new in ${ver}`, "", list(hu.map((t) => en[t] || t)), ""] : []),
  "## Installation",
  "",
  "**Mac** (Apple Silicon, macOS 15 or newer)",
  `1. Download \`${prefix}-${ver}-Mac.dmg\` (or \`-Mac.zip\`) and \`${inst}\` into your Downloads folder.`,
  `2. Open Terminal and run \`bash ~/Downloads/${inst}\`. It copies the app to Applications and removes the quarantine flag, so macOS lets the unsigned app start. If you already dragged the app to Applications from the dmg, run it anyway.`,
  "",
  "FFmpeg and mpv are included, nothing else needs to be installed.",
  "",
  "**Windows** (64-bit)",
  `- \`${prefix}-${ver}-Windows-Setup.exe\` installs the app, or`,
  `- \`${prefix}-${ver}-Windows-portable.zip\` can be extracted anywhere, even to a USB drive; start \`${name}.exe\`.`,
  "",
  "FFmpeg and mpv are included. The app is not signed, so SmartScreen may warn you the first time: click *More info*, then *Run anyway*. The portable version keeps its settings and history in a hidden `adatok` folder next to the exe.",
  "",
  "**Linux** (x86_64)",
  `1. Download \`${prefix}-${ver}-Linux-x86_64.tar.gz\` and extract it.`,
  "2. Start the `.AppImage` file. FFmpeg and mpv are included (a system mpv is used if there is one).",
];

const hungarian = [
  ...(hu.length ? [`## Újdonságok a ${ver}-${inSuffix(ver)}`, "", list(hu), ""] : []),
  "## Telepítés",
  "",
  "**Mac** (Apple Silicon, macOS 15 vagy újabb)",
  `1. Töltsd le a \`${prefix}-${ver}-Mac.dmg\` (vagy \`-Mac.zip\`) és az \`${inst}\` fájlt a Letöltések mappába.`,
  `2. A Terminálban futtasd: \`bash ~/Downloads/${inst}\`. Ez bemásolja az appot az Alkalmazások közé, és leveszi róla a karantén jelölést, így a macOS elindítja az aláírás nélküli appot. Ha az appot már áthúztad a dmg-ből, akkor is futtasd le.`,
  "",
  "Az FFmpeg és az mpv benne van, mást nem kell telepíteni.",
  "",
  "**Windows** (64 bites)",
  `- A \`${prefix}-${ver}-Windows-Setup.exe\` telepíti az appot, vagy`,
  `- a \`${prefix}-${ver}-Windows-portable.zip\` bárhová kicsomagolható, akár pendrive-ra is; indítsd a \`${name}.exe\`-t.`,
  "",
  "Az FFmpeg és az mpv benne van. Az app nincs aláírva, ezért első indításkor a SmartScreen figyelmeztethet: kattints a *További információ*, majd a *Futtatás mindenképpen* gombra. A hordozható változat a beállításokat és az előzményeket az exe melletti rejtett `adatok` mappában tartja.",
  "",
  "**Linux** (x86_64)",
  `1. Töltsd le a \`${prefix}-${ver}-Linux-x86_64.tar.gz\` fájlt, és csomagold ki.`,
  "2. Indítsd az `.AppImage` fájlt. Az FFmpeg és az mpv benne van (ha van a rendszerben mpv, azt használja).",
];

process.stdout.write([...english, "", "---", "", ...hungarian, ""].join("\n"));
