// History (Library) in the UI. The list lives on the Rust side (history.json); commands that change
// it return the updated list.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { SvelteSet } from "svelte/reactivity";
import { app } from "./app.svelte";
import { lang, t } from "./i18n";
import { formatSize, liveLen, mpvHint, pad } from "./format";
import { message } from "./dialogs.svelte";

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
  /** ids of entries finished in this run: "● New" mark */
  fresh: new SvelteSet<string>(),
  /** id of the open card */
  openId: null as string | null,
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

/** Everything that can be searched: uploader, file name, link, site, date in several forms. */
function searchText(e: Entry): string {
  const parts = [String(e.uploader || ""), String(e.name || ""), String(e.url || "")];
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
