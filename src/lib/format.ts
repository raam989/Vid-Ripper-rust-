// Text formatting and explanations of error messages.
import { app } from "./app.svelte";
import { lang, t } from "./i18n";

/** Two-digit number: 5 -> "05". */
export const pad = (n: number) => String(n).padStart(2, "0");

/** Elapsed time with or without hours: 0:05, 12:34, 1:02:03. */
export function clock(secs: number): string {
  const s = Math.max(0, Math.floor(secs));
  const h = Math.floor(s / 3600), m = Math.floor((s % 3600) / 60), x = s % 60;
  return h ? `${h}:${pad(m)}:${pad(x)}` : `${m}:${pad(x)}`;
}

/** Length as text: 45 s, 1:45, 1:02:03. */
export function liveLen(seconds: number): string {
  const secs = Math.round(seconds);
  return secs < 60 ? t("{n} mp", { n: secs }) : clock(secs);
}

/** MB/s value: 5 -> "5", 2.5 -> "2,5" (comma in Hungarian and German, point in English). */
export function fmtMb(value: number): string {
  const txt = String(Number(value));
  return lang() === "en" ? txt : txt.replace(".", ",");
}

/** A number from a field: a comma may be the decimal mark, the unit can be omitted. */
export function parseNumber(text: string): number | null {
  const cleaned = String(text).trim().toLowerCase().replace("mb/s", "").replace(",", ".").trim();
  const n = Number(cleaned);
  return cleaned && Number.isFinite(n) ? n : null;
}

export function formatDuration(seconds?: number | null): string {
  return seconds ? clock(seconds) : t("ismeretlen");
}

/** Python-like rounding ("{:.1f}" rounds halves to even; the difference does not show here). */
export function formatSize(nbytes: number, exact: boolean): string {
  const mb = nbytes / 1024 / 1024;
  const text = mb >= 1024 ? `${(mb / 1024).toFixed(2)} GB` : mb >= 100 ? `${mb.toFixed(0)} MB` : `${mb.toFixed(1)} MB`;
  return exact ? text : "~" + text;
}

/** Estimated mp3 size in bytes, from the duration and the bitrate. */
export function estimateAudioSize(duration: number | null | undefined, kbps: number): number | null {
  return duration ? (kbps * 1000) / 8 * duration : null;
}

export const FETCH_CAP = 90; // the estimated fetch progress may grow up to this percentage

/** Estimate the fetch progress from a yt-dlp message: [new percent, step name or null]. */
export function advanceFetchPct(pct: number, msg: string): [number, string | null] {
  const low = msg.toLowerCase();
  if (low.includes("extracting url")) return [Math.max(pct, 5), t("Link megnyitása")];
  if (!low.includes("downloading")) return [pct, null];
  let stage: string;
  if (["m3u8", "mpd", "manifest", "format"].some((w) => low.includes(w))) stage = t("Formátumok beolvasása");
  else if (low.includes("webpage")) stage = t("Oldal letöltése");
  else if (low.includes("thumbnail")) stage = t("Bélyegkép letöltése");
  else stage = t("Adatok lekérése");
  return [pct + (FETCH_CAP - pct) * 0.3, stage];
}

export function mpvHint(): string {
  if (app.platform === "mac") return t("Telepítés Macen: brew install mpv");
  if (app.platform === "win") return t("Telepítés Windowson: töltsd le az mpv.exe-t (mpv.io), és tedd az app mellé.");
  return t("Telepítés: sudo apt install mpv");
}

export function ffmpegHint(): string {
  if (app.platform === "mac") return t("Telepítés Macen: brew install ffmpeg");
  if (app.platform === "win")
    return t("Telepítés Windowson: winget install ffmpeg, vagy tedd az ffmpeg.exe és az ffprobe.exe fájlt az app mellé.");
  return t("Telepítés Linuxon: sudo apt install ffmpeg (vagy a saját csomagkezelőddel).");
}

/** A plain explanation of a yt-dlp error message: [text, worth retrying]. */
export function explainError(msg: string, cookieBrowser = "Nincs"): [string, boolean] {
  const low = msg.toLowerCase();
  let detail = msg.split(/\s+/).join(" ").trim();
  if (detail.length > 300) detail = detail.slice(0, 299) + "…";
  const has = (...words: string[]) => words.some((w) => low.includes(w));
  let retry = true;
  let text: string;
  if (has("operation not permitted") && has("cookies")) {
    text = t("A Safari sütijeihez az appnak Teljes lemezhozzáférés kell (Rendszerbeállítások → Adatvédelem és biztonság). Egyszerűbb, ha az Beállítások fülön a 'Nincs' opciót választod.");
    retry = false;
  } else if (has("no space left", "disk full")) {
    text = t("Elfogyott a hely a lemezen. Szabadíts fel helyet, vagy válassz másik mappát.");
    retry = false;
  } else if (has("permission denied", "errno 13")) {
    text = t("Nincs jogosultságom a kiválasztott mappába írni. Válassz másik mappát.");
    retry = false;
  } else if (has("ffmpeg", "ffprobe") && has("not found", "not installed", "no such file", "not available", "missing")) {
    text = t("Az ffmpeg hiányzik vagy nem működik. ") + ffmpegHint();
    retry = false;
  } else if (has("unsupported url")) {
    text = t("Ezt a linket az yt-dlp nem ismeri fel. Ellenőrizd, hogy a videó oldalának a linkjét másoltad-e be.");
    retry = false;
  } else if (has("live event will begin", "premieres in", "this live event", "is_upcoming", "will begin in", "waiting for scheduled stream")) {
    text = t("Az élő adás még nem kezdődött el. Próbáld újra, amikor elindul.");
  } else if (has("requested format is not available")) {
    text = t("Ez a felbontás ehhez a videóhoz nem érhető el. Kérd le újra a videó adatait, és válassz másikat.");
    retry = false;
  } else if (has("http error 429", "too many requests")) {
    text = t("Az oldal túl sok kérést kapott tőlünk (429). Várj pár percet, utána próbáld újra.");
  } else if (has("http error 410")) {
    text = t("Az oldal 410-es hibát adott: a videó megszűnt, vagy az oldal nem szolgálja ki az appot. Ha más videóval is ez van, nézd meg a Beállítások fülön, van-e yt-dlp frissítés.");
  } else if (has("http error 403", "forbidden")) {
    text = t("Az oldal elutasította a kérést (403). Lehet, hogy az oldal védelme blokkolt, vagy elavult az yt-dlp: nézd meg a Beállítások fülön, van-e frissítés.");
  } else if (has("http error 404", "video unavailable", "has been removed", "does not exist", "no longer available", "private video")) {
    text = t("A videó nem található: lehet, hogy törölték, vagy privát lett.");
  } else if (has("sign in", "log in", "login required", "members only", "premium")) {
    text = t("A videó megtekintéséhez bejelentkezés kell. A Beállítások fülön kiválaszthatod a böngészőt, amelyből az app átveszi a sütiket.");
  } else if (has("http error 500", "http error 502", "http error 503", "http error 504")) {
    text = t("Az oldal szervere hibázik. Próbáld meg később.");
  } else if (has("getaddrinfo", "name resolution", "network is unreachable", "no route to host", "connection refused", "connection reset", "connection aborted", "timed out", "timeout", "unable to download webpage", "urlopen error", "remote end closed", "ssl", "transporterror")) {
    text = t("Nem érem el az oldalt. Ellenőrizd az internetkapcsolatot; ha az működik, lehet, hogy az oldal éppen nem válaszol.");
  } else {
    text = t("Ismeretlen hiba történt.");
  }
  if (cookieBrowser !== "Nincs" && retry && text === t("Ismeretlen hiba történt.")) {
    text += t(" A Beállítások fülön a sütik a(z) {cookie_browser} böngészőből jönnek; próbáld meg a 'Nincs' opcióval.", { cookie_browser: browserLabel(cookieBrowser) });
  }
  return [t("{text}\n\nRészletek: {detail}", { text, detail }), retry];
}

/** The name of the cookie browser in the UI (by its settings.json key, see browsers.rs). */
const BROWSER_LABELS: Record<string, string> = {
  safari: "Safari", chrome: "Chrome", firefox: "Firefox", edge: "Edge", brave: "Brave", opera: "Opera",
  operagx: "Opera GX", vivaldi: "Vivaldi", chromium: "Chromium", zen: "Zen", librewolf: "LibreWolf", whale: "Whale",
};
export function browserLabel(key: string): string {
  return BROWSER_LABELS[key] ?? key;
}

/** Time from text to seconds: "90", "1:30", "1:02:03", "1.30" all work. null if invalid. */
export function parseTimecode(text: string): number | null {
  const s = (text || "").trim().replace(/\./g, ":").replace(/,/g, ":");
  if (!s) return null;
  const parts = s.split(":");
  if (parts.length > 3 || !parts.every((p) => /^\d+$/.test(p.trim()))) return null;
  const nums = parts.map((p) => parseInt(p, 10));
  if (nums.slice(1).some((n) => n >= 60)) return null;
  return nums.reduce((total, n) => total * 60 + n, 0);
}

/** The selected part in the file name: _1m30s-2m45s (with hours: _1h02m05s-...). */
export function clipSuffix(start: number, end: number): string {
  const part = (sec: number) => {
    sec = Math.floor(sec);
    const h = Math.floor(sec / 3600), m = Math.floor((sec % 3600) / 60), s = sec % 60;
    return h ? `${h}h${pad(m)}m${pad(s)}s` : `${m}m${pad(s)}s`;
  };
  return `_${part(start)}-${part(end)}`;
}

const SUB_LANG_NAMES: Record<string, string> = {
  hu: "Magyar", en: "Angol", de: "Német", fr: "Francia", es: "Spanyol", it: "Olasz", pt: "Portugál",
  nl: "Holland", pl: "Lengyel", cs: "Cseh", sk: "Szlovák", ro: "Román", ru: "Orosz", uk: "Ukrán",
  hr: "Horvát", sr: "Szerb", sv: "Svéd", fi: "Finn", da: "Dán", no: "Norvég", tr: "Török", el: "Görög",
  ja: "Japán", ko: "Koreai", zh: "Kínai", ar: "Arab", hi: "Hindi",
};

export interface SubChoice { key: string; lang: string; kind: "manual" | "auto" | "auto_tr"; name: string }

/** Label of a subtitle in the picker. */
export function subLabel(c: SubChoice): string {
  const base = c.lang.split("-")[0].toLowerCase();
  let name: string;
  if (SUB_LANG_NAMES[base]) {
    name = t(SUB_LANG_NAMES[base]);
    if (base !== c.lang.toLowerCase()) name = `${name} (${c.lang})`;
  } else name = c.name || c.lang;
  if (c.kind === "auto") return t("{label} (automatikus)", { label: name });
  if (c.kind === "auto_tr") return t("{label} (automatikus fordítás)", { label: name });
  return name;
}

/** http(s) links found in the text, in order, without repeats. */
export function extractLinks(text: string): string[] {
  const out: string[] = [];
  for (const m of (text || "").match(/https?:\/\/[^\s<>"']+/g) ?? []) if (!out.includes(m)) out.push(m);
  return out;
}

/** For comparing: lower-case host, without the part after # and the trailing /. */
export function normUrl(url: string): string {
  let u = String(url || "").trim().split("#")[0].replace(/\/+$/, "");
  const m = /^([a-z][a-z0-9+.-]*:\/\/)([^/?]*)(.*)$/i.exec(u);
  if (m) u = m[1] + m[2].toLowerCase() + m[3];
  return u;
}

export function isYoutubeUrl(url: string): boolean {
  try {
    const host = new URL(url).hostname.toLowerCase();
    return host === "youtu.be" || host === "youtube.com" || host.endsWith(".youtube.com");
  } catch {
    return false;
  }
}
