// The history (Library) in the UI. The list lives on the Rust side (history.json); the commands
// that change it return the updated list.
import { Channel, convertFileSrc, invoke } from "@tauri-apps/api/core";
import { open as openDialog } from "@tauri-apps/plugin-dialog";
import { SvelteSet } from "svelte/reactivity";
import { app } from "./app.svelte";
import { lang, t } from "./i18n";
import { formatSize, liveLen, mpvHint, pad } from "./format";
import { message, notice } from "./dialogs.svelte";
import { lock } from "./lock.svelte";
import { showToast } from "./toasts.svelte";

export interface Entry {
  id: string;
  name: string;
  path: string;
  folder?: string;
  size?: number | null;
  url?: string;
  date?: string;
  uploader?: string;
  title?: string;
  thumb?: string;
  upload_date?: string;
  duration?: number;
  [key: string]: unknown;
}

export const HIST_PAGE = 100; // this many cards show at once ("More" button)

export const history = $state({
  entries: [] as Entry[],
  thumbDir: "",
  /** paths of files no longer on disk */
  // SvelteSet is a reactive set: when it changes, the cards update too
  missing: new SvelteSet<string>(),
  /** ids of the entries finished now (in this run): the "● New" mark */
  fresh: new SvelteSet<string>(),
  /** id of the opened card */
  openId: null as string | null,
  /** searching a folder for missing files: number of folders checked, or null if not running */
  scanDirs: null as number | null,
  /** adding videos from the computer: [done, total], or null if not running */
  adding: null as [number, number] | null,
});

export function setEntries(list: Entry[]) {
  history.entries = list;
}

export function thumbSrc(e: Entry): string {
  return e.thumb && history.thumbDir ? convertFileSrc(`${history.thumbDir}/${e.thumb}`) : "";
}

/** Lower-case text without accents for searching ("ő" and "o" count as the same). */
export function fold(text: string): string {
  return String(text).normalize("NFKD").replace(/\p{M}/gu, "").toLocaleLowerCase();
}

const HU_MONTHS = ["január", "február", "március", "április", "május", "június", "július",
  "augusztus", "szeptember", "október", "november", "december"];

function hostOf(url?: string): string {
  try {
    return new URL(url || "").hostname.toLowerCase();
  } catch {
    return "";
  }
}

/** Short site name from the link (e.g. YouTube, Twitch), or empty text. */
export function siteLabel(url?: string): string {
  let host = hostOf(url);
  if (host.startsWith("www.") || host.startsWith("m.")) host = host.split(".").slice(1).join(".");
  const known: Record<string, string> = {
    "youtube.com": "YouTube", "youtu.be": "YouTube", "twitch.tv": "Twitch", "vimeo.com": "Vimeo",
    "facebook.com": "Facebook", "instagram.com": "Instagram", "tiktok.com": "TikTok", "x.com": "X",
    "twitter.com": "X", "soundcloud.com": "SoundCloud", "dailymotion.com": "Dailymotion",
  };
  if (known[host]) return known[host];
  const labels = host.split(".");
  if (labels.length >= 2) {
    const l = labels[labels.length - 2];
    return l.charAt(0).toUpperCase() + l.slice(1).toLowerCase();
  }
  return host;
}

/** Like Python datetime.fromisoformat: reads the date as local time. */
function parseDate(iso?: string): Date | null {
  if (!iso) return null;
  const m = /^(\d{4})-(\d{2})-(\d{2})(?:[T ](\d{2}):(\d{2})(?::(\d{2}))?)?/.exec(iso);
  if (!m) return null;
  return new Date(+m[1], +m[2] - 1, +m[3], +(m[4] ?? 0), +(m[5] ?? 0), +(m[6] ?? 0));
}


/** Download time in the language's usual format (hu: 2026.11.29 21:05). */
export function formatHistoryDate(iso?: string): string {
  const d = parseDate(iso);
  if (!d) return t("ismeretlen");
  const [y, mo, day, h, mi] = [d.getFullYear(), pad(d.getMonth() + 1), pad(d.getDate()), pad(d.getHours()), pad(d.getMinutes())];
  if (lang() === "de") return `${day}.${mo}.${y} ${h}:${mi}`;
  if (lang() === "en") return `${y}-${mo}-${day} ${h}:${mi}`;
  return `${y}.${mo}.${day} ${h}:${mi}`;
}

/** Original upload date: from the saved data, or from the start of the file name (yyyy_mm_dd_). */
export function entryUploadDate(e: Entry): string {
  const raw = String(e.upload_date || "");
  const base = String(e.name || "").split(/[\\/]/).pop() || "";
  const m = /^(\d{4})(\d{2})(\d{2})$/.exec(raw) || /^(\d{4})_(\d{2})_(\d{2})_/.exec(base);
  if (!m) return "";
  const [, y, mo, d] = m;
  if (lang() === "de") return `${d}.${mo}.${y}`;
  if (lang() === "en") return `${y}-${mo}-${d}`;
  return `${y}.${mo}.${d}.`;
}


/** The line under the title: original upload date and length (if known). */
export function entryFacts(e: Entry): string {
  const parts: string[] = [];
  const up = entryUploadDate(e);
  if (up) parts.push(t("Feltöltve: {x}", { x: up }));
  if (typeof e.duration === "number" && e.duration > 0) parts.push(t("Hossz: {x}", { x: liveLen(e.duration) }));
  return parts.join(" · ") || entryMeta(e);
}

/** Fallback line: uploader · site · size · time. */
function entryMeta(e: Entry): string {
  const parts: string[] = [];
  const uploader = String(e.uploader || "").split(/\s+/).join(" ").trim();
  if (uploader) parts.push(uploader);
  const site = siteLabel(e.url);
  if (site) parts.push(site);
  if (typeof e.size === "number") parts.push(formatSize(e.size, false));
  const d = parseDate(e.date);
  if (d) parts.push(isToday(d) ? `${pad(d.getHours())}:${pad(d.getMinutes())}` : formatHistoryDate(e.date));
  return parts.join(" · ");
}


function isToday(d: Date) {
  const n = new Date();
  return d.getFullYear() === n.getFullYear() && d.getMonth() === n.getMonth() && d.getDate() === n.getDate();
}

/** Group when sorting by date: TODAY, YESTERDAY, EARLIER. */
export function groupOf(e: Entry): string {
  const d = parseDate(e.date);
  if (!d) return t("KORÁBBAN");
  const today = new Date();
  today.setHours(0, 0, 0, 0);
  const day = new Date(d);
  day.setHours(0, 0, 0, 0);
  const diff = Math.round((today.getTime() - day.getTime()) / 86400000);
  return diff === 0 ? t("MA") : diff === 1 ? t("TEGNAP") : t("KORÁBBAN");
}

/** Everything you can search for: uploader, file name, link, site, date in several forms. */
function searchText(e: Entry): string {
  // the title too (a manually added file's title can differ from the file name)
  const parts = [String(e.uploader || ""), String(e.name || ""), String(e.title || ""), String(e.url || "")];
  let host = hostOf(e.url);
  if (host.startsWith("www.")) host = host.slice(4);
  if (host) {
    parts.push(host);
    const labels = host.split(".");
    if (labels.length >= 2) parts.push(labels[labels.length - 2]);
  }
  const d = parseDate(e.date);
  if (d) {
    const [y, m, day] = [d.getFullYear(), pad(d.getMonth() + 1), pad(d.getDate())];
    const month = HU_MONTHS[d.getMonth()];
    parts.push(`${y}-${m}-${day}`, `${y}.${m}.${day}`, `${y}/${m}/${day}`, `${y}. ${m}. ${day}.`,
      `${y}.${m}.${day}.`, `${day}.${m}.${y}`, month, t(month), String(y));
  }
  return fold(parts.join(" "));
}

/** True if every word of the query is in the entry's data. */
export function matches(e: Entry, query: string): boolean {
  const words = fold(query).split(/\s+/).filter(Boolean);
  if (!words.length) return true;
  const text = searchText(e);
  return words.every((w) => text.includes(w));
}

const AUDIO_EXTS = [".mp3", ".m4a", ".aac", ".wav", ".flac", ".ogg", ".opus"];
export const entryKind = (e: Entry) =>
  AUDIO_EXTS.some((x) => String(e.path || e.name || "").toLowerCase().endsWith(x)) ? "audio" : "video";

export type Sort = "date" | "name" | "size";
export type Kind = "all" | "video" | "audio";

/** The visible entries: filtered (search, type) and sorted. */
export function historyView(list: Entry[], query: string, sort: Sort, kind: Kind): Entry[] {
  const out = list.filter((e) => matches(e, query) && (kind === "all" || entryKind(e) === kind));
  if (sort === "name") {
    const keyed = out.map((e) => [fold(e.name || ""), e] as const);
    keyed.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0));
    return keyed.map((k) => k[1]);
  }
  if (sort === "size") return out.sort((a, b) => (b.size || 0) - (a.size || 0));
  return out.sort((a, b) => (String(b.date || "") > String(a.date || "") ? 1 : String(b.date || "") < String(a.date || "") ? -1 : 0));
}

export function historyLabel(e: Entry): string {
  const uploader = String(e.uploader || "").split(/\s+/).join(" ").trim() || t("ismeretlen");
  return `${uploader} - ${e.name}`;
}

/** Whether the files exist, and the duration of old entries (in the background, on the Rust side). */
export async function checkMissing() {
  const r = await invoke<{ missing: string[]; history: Entry[] | null }>("history_check");
  history.missing = new SvelteSet(r.missing);
  if (r.history) history.entries = r.history;
}

/** Python-like ISO date (local time, to the second, no time zone). */
export function nowIso(): string {
  const d = new Date();
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

/** Clicking a notification or a finished download: the Library, with the first entry open. */
export function openEntries(ids: string[]) {
  app.page = "hist";
  const id = ids.find((x) => history.entries.some((e) => e.id === x));
  if (id) {
    history.openId = id;
    // after rendering, the card scrolls into view
    setTimeout(() => document.querySelector(`[data-entry="${id}"]`)?.scrollIntoView({ block: "nearest", behavior: "smooth" }), 80);
  }
}

// ---------- playback ----------

/** Play with mpv (the app's player). */
export async function playEntry(e: Entry) {
  try {
    await invoke("play_mpv", { path: e.path, title: historyLabel(e), audio: entryKind(e) === "audio" });
  } catch (err) {
    if (String(err) === "missing") {
      message("warning", t("A fájl már nem található ezen az útvonalon:\n\n{x}", { x: e.path }));
    } else if (String(err).startsWith("noaccess:")) {
      message("warning", noAccessText(e.path, String(err).slice(9)));
    } else if (String(err) === "mpv") {
      message("warning", t("A lejátszóhoz az mpv kell, de nincs telepítve.\n") + mpvHint());
    } else {
      message("warning", t("Nem sikerült elindítani az mpv lejátszót."));
    }
  }
}

/** The file is visible but not readable (e.g. a missing macOS permission for a NAS). */
function noAccessText(path: string, detail: string): string {
  let text = t("Az app nem tudja megnyitni ezt a fájlt:\n\n{x}", { x: path });
  if (app.platform === "mac") {
    text += "\n\n" + t("Ha hálózati meghajtón (NAS) van, a macOS-ben engedélyezni kell a hozzáférést: Rendszerbeállítások → Adatvédelem és biztonság → Fájlok és mappák → Hálózati kötetek.");
  }
  return `${text}\n\n${t("Részletek: {x}", { x: detail })}`;
}

/** Open with the system default player. */
export async function playDefault(e: Entry) {
  const exists = (await invoke<string[]>("existing_files", { paths: [e.path] })).length > 0;
  if (!exists) {
    message("warning", t("A fájl már nem található ezen az útvonalon:\n\n{x}", { x: e.path }));
    return;
  }
  if (!(await invoke<boolean>("open_default", { path: e.path }))) {
    message("warning", t("Nem sikerült megnyitni a fájlt az alapértelmezett programmal."));
  }
}

/** Label of the "Play (QuickTime)" button: without the " Player" ending. */
export function defaultLabel(name: string | null): string {
  if (name && name.toLowerCase().endsWith(" player") && name.length > 12) name = name.slice(0, -7);
  return name ? t("Lejátszás ({name})", { name }) : t("Lejátszás (alap)");
}

// ---------- fixing missing files ----------

/** The file types shown in the file picker (video and audio). */
export const MEDIA_EXTS = ["mp4", "mkv", "webm", "mov", "m4v", "avi", "mp3", "m4a", "aac", "wav", "flac", "ogg", "opus"];

/** Number of entries whose file is missing. */
export const missingCount = () => history.entries.filter((e) => history.missing.has(e.path)).length;

/** "Set location…": pick the entry's file at its new place. */
export async function relinkEntry(e: Entry) {
  const folder = e.folder || String(e.path || "").replace(/[\\/][^\\/]*$/, "");
  const picked = await openDialog({
    title: t("Hol van most ez a fájl? {x}", { x: e.name }),
    defaultPath: folder || undefined,
    filters: [{ name: t("Videó és hang"), extensions: MEDIA_EXTS }],
  });
  if (typeof picked !== "string" || !picked) return;
  try {
    setEntries(await invoke<Entry[]>("history_relink", { id: e.id, path: picked }));
    await checkMissing();
  } catch (err) {
    if (String(err) === "duplicate") {
      message("warning", t("Ez a fájl már egy másik bejegyzéshez tartozik a Könyvtárban:\n\n{x}", { x: picked }));
    } else {
      message("warning", t("A fájl már nem található ezen az útvonalon:\n\n{x}", { x: picked }));
    }
  }
}

interface ScanResult {
  found: [string, string][];
  not_found: string[];
  ambiguous: [string, string[]][];
  cancelled: boolean;
}

/** "Search folder for missing…": goes through the chosen folder with its subfolders and updates the
 *  entries with the videos found by file name. A summary at the end. */
export async function scanMissing() {
  if (history.scanDirs !== null) return;
  const picked = await openDialog({ directory: true, title: t("Melyik mappában keressem a hiányzó videókat?") });
  if (typeof picked !== "string" || !picked) return;
  const before = new Map(history.entries.map((e) => [e.id, e]));
  history.scanDirs = 0;
  const progress = new Channel<number>();
  progress.onmessage = (n) => {
    if (history.scanDirs !== null) history.scanDirs = n;
  };
  let r: { result: ScanResult; history: Entry[] };
  try {
    r = await invoke("history_scan", { dir: picked, onProgress: progress });
  } catch (err) {
    message("warning", t("A keresés nem sikerült.") + "\n\n" + t("Részletek: {x}", { x: String(err) }));
    return;
  } finally {
    history.scanDirs = null;
  }
  if (r.result.cancelled) return;
  setEntries(r.history);
  await checkMissing();
  // if the app got locked meanwhile, no summary (it would show the video names)
  if (!lock.locked) notice(t("Hiányzók keresése"), scanSummary(r.result, before));
}

/** The summary text: how many were found, how many not, and the list of files found in several places. */
function scanSummary(r: ScanResult, entries: Map<string, Entry>): string {
  const parts: string[] = [];
  if (r.found.length) parts.push(t("Megtalált videók: {n}", { n: r.found.length }));
  if (r.not_found.length) parts.push(t("Nem található: {n}", { n: r.not_found.length }));
  if (r.ambiguous.length) parts.push(t("Több helyen is szerepel: {n}", { n: r.ambiguous.length }));
  let text = parts.join("\n") || t("Nincs hiányzó videó.");
  if (r.found.length) text += "\n\n" + t("A megtalált videók bejegyzései frissültek.");
  if (r.ambiguous.length) {
    const lines = r.ambiguous.slice(0, 5).map(([id, paths]) => {
      const name = entries.get(id)?.name ?? id;
      const where = paths.slice(0, 3).map((p) => "  " + p).join("\n");
      return `${name}\n${where}${paths.length > 3 ? "\n  …" : ""}`;
    });
    const more = r.ambiguous.length > 5 ? t("\n... és még {x}", { x: r.ambiguous.length - 5 }) : "";
    text += "\n\n" + t("Ezeket nem párosítottam, mert több fájl is illik rájuk. A kártyán a „Hely megadása…” gombbal választhatsz:")
      + "\n\n" + lines.join("\n\n") + more;
  }
  return text;
}

/** Stop the running search. */
export function cancelScan() {
  invoke("history_scan_cancel");
}

// ---------- adding videos from the computer ----------

/** True if the entry was added by hand (not downloaded by the app, no original link). */
export const isLocal = (e: Entry) => e.source === "local" || e.source === "merge";

/** "Add video…": files from the computer into the Library (no download). Without `paths` a file
 *  picker opens (several files can be chosen). */
export async function addLocalFiles(paths?: string[]) {
  if (history.adding !== null || lock.locked) return;
  if (!paths) {
    const picked = await openDialog({
      multiple: true,
      title: t("Videó hozzáadása a Könyvtárhoz"),
      filters: [{ name: t("Videó és hang"), extensions: MEDIA_EXTS }],
    });
    if (!picked) return;
    paths = Array.isArray(picked) ? picked : [picked];
  }
  if (!paths.length) return;
  app.page = "hist";
  history.adding = [0, paths.length];
  const progress = new Channel<[number, number]>();
  progress.onmessage = (p) => {
    if (history.adding !== null) history.adding = p;
  };
  let r: { history: Entry[]; added: string[]; already: string[]; failed: string[]; dropped: number };
  try {
    r = await invoke("history_add_local", { paths, onProgress: progress });
  } catch (err) {
    if (String(err) === "disabled") message("warning", t("Az előzmények ki vannak kapcsolva") + "\n\n" + t("A Beállításokban bekapcsolhatod."));
    else message("warning", t("Nem sikerült hozzáadni a videókat.") + "\n\n" + t("Részletek: {x}", { x: String(err) }));
    return;
  } finally {
    history.adding = null;
  }
  setEntries(r.history);
  for (const id of r.added) history.fresh.add(id);
  if (r.added.length) checkMissing();
  const problems: string[] = [];
  const names = (list: string[]) =>
    list.slice(0, 5).map((p) => "  " + p.split(/[\\/]/).pop()).join("\n") + (list.length > 5 ? t("\n... és még {x}", { x: list.length - 5 }) : "");
  if (r.failed.length) problems.push(t("Ezek nem videó- vagy hangfájlok, vagy nem olvashatók:") + "\n" + names(r.failed));
  if (r.already.length) problems.push(t("Ezek már szerepelnek a Könyvtárban:") + "\n" + names(r.already));
  if (r.dropped) problems.push(t("A Könyvtár mérete miatt a legrégebbi {n} bejegyzés kikerült a listából (a fájlok a lemezen maradnak).", { n: r.dropped }));
  if (problems.length) {
    const head = r.added.length ? t("Hozzáadott videók: {n}", { n: r.added.length }) + "\n\n" : "";
    notice(t("Videó hozzáadása a Könyvtárhoz"), head + problems.join("\n\n"));
  } else if (r.added.length) {
    showToast({ title: t("Hozzáadott videók: {n}", { n: r.added.length }), message: t("A Könyvtárban megtalálod őket.") });
  }
}
