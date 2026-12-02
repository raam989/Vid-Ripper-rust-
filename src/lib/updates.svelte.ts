// Updating yt-dlp and deno. At startup and every 6 hours it checks in the background for a newer
// yt-dlp or deno; if there is one, a red bar shows on the Downloader and it can be downloaded and
// installed with one button in Settings. deno is here because yt-dlp runs YouTube's JavaScript with
// it, and a newer yt-dlp may need a newer deno. The update goes into the data folder and is used
// from the next download on (no restart needed).
import { Channel, invoke } from "@tauri-apps/api/core";
import { message } from "./dialogs.svelte";
import { explainError } from "./format";
import { t } from "./i18n";

export const UPDATE_CHECK_INTERVAL_MS = 6 * 3600 * 1000;

export type ToolKey = "ytdlp" | "deno";
/** the order on the card and when installing */
export const TOOLS: [ToolKey, string][] = [["ytdlp", "yt-dlp"], ["deno", "deno"]];

interface ToolState {
  /** the version in use ("" if missing or unknown) */
  current: string;
  /** the latest release ("" if not checked yet, or failed) */
  latest: string;
  newer: boolean;
}

export const updates = $state({
  ytdlp: { current: "", latest: "", newer: false } as ToolState,
  deno: { current: "", latest: "", newer: false } as ToolState,
  checking: false,
  busy: false,
  /** the status line on the update card */
  status: "",
});

/** Is a newer version of either available (the Downloader bar and the button follow this). */
export function anyNewer(): boolean {
  return updates.ytdlp.newer || updates.deno.newer;
}

/** The updatable programs as text, e.g. "yt-dlp 2026.12.01, deno 2.10.0". */
export function newerList(): string {
  return TOOLS.filter(([k]) => updates[k].newer).map(([k, name]) => `${name} ${updates[k].latest}`).join(", ");
}

export async function loadVersions() {
  const v = await invoke<Record<ToolKey, string>>("tool_versions");
  updates.ytdlp.current = v.ytdlp;
  updates.deno.current = v.deno;
}

/** Look for updates; `manual`: from the button (then errors are shown too). */
export async function checkUpdate(manual = false) {
  if (updates.checking || updates.busy) return;
  updates.checking = true;
  if (manual) updates.status = t("Frissítés keresése...");
  try {
    const res = await invoke<Record<ToolKey, { latest: string; newer: boolean }>>("tools_latest");
    for (const [k] of TOOLS) {
      updates[k].latest = res[k].latest;
      updates[k].newer = res[k].newer;
    }
    const failed = TOOLS.filter(([k]) => !res[k].latest).map(([, name]) => name);
    if (anyNewer()) updates.status = t("Új verzió érhető el: {latest_ytdlp}", { latest_ytdlp: newerList() });
    else if (manual) updates.status = failed.length
      ? t("Nem sikerült megnézni, van-e új verzió ebből: {name}.", { name: failed.join(", ") })
      : t("A deno és a yt-dlp naprakész.");
  } catch {
    if (manual) updates.status = t("Nem sikerült megnézni az új verziót. Van internet?");
  } finally {
    updates.checking = false;
  }
}

/** Download and install all newer versions one after another (yt-dlp first, then deno). */
export async function installUpdate() {
  if (!anyNewer() || updates.busy) return;
  updates.busy = true;
  const done: string[] = [];
  try {
    for (const [key, name] of TOOLS) {
      const tool = updates[key];
      if (!tool.newer || !tool.latest) continue;
      updates.status = `${name}: ${t("Letöltés indul...")}`;
      const progress = new Channel<[number, number]>();
      progress.onmessage = ([got, total]) => {
        const pct = total ? Math.floor((got * 100) / total) : null;
        const text = pct === null ? t("Letöltés...") : pct >= 100 ? t("Ellenőrzés és telepítés...") : t("Letöltés: {pct}%", { pct });
        updates.status = `${name}: ${text}`;
      };
      try {
        const ver = await invoke<string>("tool_install", { tool: key, version: tool.latest, onProgress: progress });
        tool.newer = false;
        done.push(`${name} ${ver}`);
      } catch (e) {
        updates.status = t("A frissítés nem sikerült.");
        const text = String(e).includes("http") || String(e).includes("dns") ? explainError(String(e))[0] : String(e);
        message("error", t("A(z) {name} frissítése nem sikerült.\n\n", { name }) + text);
        return; // do not start the rest: the cause (e.g. no internet) is probably the same there
      }
    }
    updates.status = t("Kész: {list} telepítve, a következő letöltéstől már ez fut.", { list: done.join(", ") });
  } finally {
    // the versions in use on the card (on error too: what was installed so far counts)
    if (done.length) await loadVersions().catch(() => {});
    updates.busy = false;
  }
}
