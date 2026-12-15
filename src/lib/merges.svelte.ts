// Merging videos: the merge dialog and the cards of running merges in the IN PROGRESS part of the
// Library. The merge itself runs on the Rust side (merge.rs, ffmpeg); we start it from here, and
// progress comes on the channel. Independent of the download queue (it does not wait for the
// parallel download limit, and it is not saved to queue.json, like live recordings).
import { Channel, invoke } from "@tauri-apps/api/core";
import { app } from "./app.svelte";
import { liveLen } from "./format";
import { history, nowIso, openEntries, setEntries, type Entry } from "./history.svelte";
import { t } from "./i18n";
import { lock } from "./lock.svelte";
import { showToast } from "./toasts.svelte";

/** A file's data from ffprobe (merge.rs InputInfo). */
export interface InputInfo {
  path: string;
  duration: number;
  width: number;
  height: number;
  fps: number;
  has_video: boolean;
  has_audio: boolean;
  hdr: boolean;
  vcodec: string;
  acodec: string;
  pix_fmt: string;
  sample_rate: number;
  channels: number;
  bit_rate: number;
}

/** What the merge will be (merge.rs Plan). */
export interface Plan {
  copy: boolean;
  ext: string;
  width: number;
  height: number;
  fps: number;
  same_size: boolean;
  audio_only: boolean;
  duration: number;
  error: string | null;
  /** the reasons for re-encoding (merge.rs reasons), see mergeReasonText */
  reasons: string[];
}

/** A video in the merge list. `thumb`: the name of the Library thumbnail, if it comes from there. */
export interface MergeItem {
  path: string;
  title: string;
  thumb?: string;
}

export interface MergeSpec {
  id: string;
  paths: string[];
  titles: string[];
  scale: string;
  fade: number;
  folder: string;
  name: string;
  /** name to use if `name` is empty without the characters not allowed in file names (in the app's language) */
  fallback_name: string;
  temp_local: boolean;
  temp_dir: string | null;
  kbps: number;
}

export interface MergeCleanup { paths: string[]; entryIds: string[] }

export interface MergeJob {
  id: string;
  spec: MergeSpec;
  title: string;
  /** thumbnail of the merged file (the first video's), if any */
  thumb: string | null;
  state: "active" | "error" | "cancelled";
  /** merge while downloading: the parts and their entries to delete after a successful merge */
  cleanup: MergeCleanup | null;
  pct: number;
  text: string;
  canCancel: boolean;
  /** when re-encoding: why (the card shows it, because it takes longer) */
  reason: string;
}

type MergeEvent =
  | { kind: "progress"; pct: number }
  | { kind: "plan"; copy: boolean; reasons: string[] }
  | { kind: "done"; path: string; size: number | null; duration: number; thumb: string | null }
  | { kind: "error"; message: string }
  | { kind: "cancelled" };

export const merges = $state({
  jobs: [] as MergeJob[],
  /** the merge dialog: the initial list, or null if it is not open */
  dialog: null as MergeItem[] | null,
  /** the Cmd+K "Merge videos…" request: the Library switches to selection mode */
  request: false,
});

let counter = 0;

export const activeMerges = () => merges.jobs.filter((j) => j.state === "active").length;

/** A readable error message (from the short codes of the Rust side). */
export function mergeErrorText(code: string): string {
  if (code.startsWith("missing:")) return t("A fájl már nem található ezen az útvonalon:\n\n{x}", { x: code.slice(8) });
  if (code.startsWith("notmedia:")) return t("Ez a fájl nem videó vagy hang, ezért nem fűzhető össze:\n\n{x}", { x: code.slice(9) });
  const known: Record<string, string> = {
    few: t("Legalább két videó kell az összefűzéshez."),
    mixed_audio: t("Hangfájl videóval nem fűzhető össze. Csak videókat vagy csak hangfájlokat válassz."),
    mixed_hdr: t("HDR és nem HDR videó nem fűzhető össze, mert a színek nem lennének jók. A HDR videókat külön fűzd össze."),
    hdr_encode: t("HDR videók csak akkor fűzhetők össze, ha egyforma a formátumuk és a felbontásuk, és nincs átmenet."),
    folder: t("A kiválasztott mappa nem létezik."),
    "no h264 encoder": t("Az ffmpeg-ből hiányzik a videókódoló (H.264), ezért nem lehet újrakódolni."),
    ffmpeg: t("Az összefűzéshez ffmpeg kell, de nem található."),
  };
  if (known[code]) return known[code];
  return t("Az összefűzés nem sikerült.") + "\n\n" + t("Részletek: {x}", { x: code });
}

/** The reasons for re-encoding as part of a sentence ("the frame rate differs (25 and 50 fps)"). */
export function mergeReasonText(reasons: string[]): string {
  const list = (v: string) => v.split(",").join(t(" és "));
  const parts = reasons.map((r) => {
    const [code, ...rest] = r.split(":");
    const v = rest.join(":");
    switch (code) {
      case "fade": return t("elsötétülés a videók között");
      case "scale": return t("más méretre kérted");
      case "size": return t("eltér a felbontás ({x})", { x: list(v) });
      case "fps": return t("eltér a képfrissítés ({x} kép/mp)", { x: list(v) });
      case "vcodec": return t("eltér a videó formátuma ({x})", { x: list(v) });
      case "pix_fmt": return t("eltér a színformátum ({x})", { x: list(v) });
      case "audio_missing": return t("van, amelyikben nincs hang");
      case "audio": return v.includes(",") ? t("eltér a hang formátuma ({x})", { x: list(v) }) : t("a hang nem mp3 ({x})", { x: v });
      default: return r;
    }
  });
  return parts.length ? parts.join(", ") : t("eltérő formátum");
}

/** The merge dialog with the given videos (selected in the Library). */
export function openMergeDialog(items: MergeItem[]) {
  if (lock.locked) return;
  app.page = "hist";
  merges.dialog = items;
}

/** Start: a card in the IN PROGRESS part, runs on the Rust side. */
export function startMerge(spec: Omit<MergeSpec, "id" | "fallback_name" | "temp_local" | "temp_dir" | "kbps">, thumb: string | null, cleanup: MergeCleanup | null = null) {
  const full: MergeSpec = {
    ...spec, id: `merge${Date.now()}_${++counter}`, fallback_name: t("Összefűzött videó"), temp_local: app.settings.temp_local !== false,
    temp_dir: app.settings.temp_dir ?? null, kbps: 192,
  };
  const job: MergeJob = { id: full.id, spec: full, title: spec.name, thumb, state: "active", pct: 0, text: t("Indul..."), canCancel: true, cleanup, reason: "" };
  merges.jobs.push(job);
  run(merges.jobs[merges.jobs.length - 1]);
}

function run(job: MergeJob) {
  const events = new Channel<MergeEvent>();
  events.onmessage = (e) => onEvent(job, e);
  invoke("start_merge", { spec: job.spec, thumb: job.thumb, events });
}

function onEvent(job: MergeJob, e: MergeEvent) {
  if (e.kind === "progress") {
    if (job.state !== "active" || !job.canCancel) return;
    job.pct = e.pct;
    job.text = t("Összefűzés: {pct}%", { pct: Math.floor(e.pct) });
  } else if (e.kind === "plan") {
    job.reason = e.copy ? "" : t("Újrakódolás, ez tovább tart: {x}.", { x: mergeReasonText(e.reasons) });
  } else if (e.kind === "done") {
    done(job, e.path, e.size, e.duration, e.thumb);
  } else if (e.kind === "error") {
    job.state = "error";
    job.canCancel = false;
    job.text = mergeErrorText(e.message);
    if (app.settings.notify_popup !== false) {
      showToast({ kind: "error", header: t("Nem sikerült az összefűzés"), title: job.title, action: () => (app.page = "hist") }, lock.locked);
    }
  } else if (e.kind === "cancelled") {
    job.state = "cancelled";
    job.canCancel = false;
    job.text = t("Megszakítva");
    setTimeout(() => removeMerge(job), 1500);
  }
}

/** Done: a new entry in the Library (with the first video's thumbnail), the card goes away. */
async function done(job: MergeJob, path: string, size: number | null, duration: number, thumb: string | null) {
  const name = path.split(/[\\/]/).pop()!;
  const entry: Partial<Entry> = {
    name, path, folder: job.spec.folder, size, date: nowIso(), title: name.replace(/\.[^.]+$/, ""),
    duration: Math.round(duration), source: "merge",
  };
  if (thumb) entry.thumb = thumb;
  let id: string | null = null;
  if (app.settings.history_limit !== 0) {
    const list = await invoke<Entry[]>("history_add", { entry }).catch(() => null);
    if (list) {
      setEntries(list);
      if (list.length && list[0].path === path) {
        id = list[0].id;
        history.fresh.add(id);
      }
    }
  }
  // delete the separate videos (unless keeping them was asked for), from the Library too
  if (job.cleanup) {
    await invoke("delete_merge_parts", { paths: job.cleanup.paths }).catch(() => 0);
    if (job.cleanup.entryIds.length) {
      const list = await invoke<Entry[]>("history_remove", { ids: job.cleanup.entryIds }).catch(() => null);
      if (list) setEntries(list);
    }
  }
  removeMerge(job);
  if (app.settings.notify_sound !== false) invoke("play_done_sound");
  if (app.settings.notify_popup !== false) {
    showToast({
      header: t("Kész az összefűzés"), title: entry.title!, message: liveLen(duration),
      action: () => (id ? openEntries([id]) : (app.page = "hist")),
    }, lock.locked);
  }
}

export function cancelMerge(job: MergeJob) {
  if (job.state !== "active" || !job.canCancel) return;
  job.canCancel = false;
  job.text = t("Megszakítás...");
  invoke("cancel", { id: job.id });
}

export function retryMerge(job: MergeJob) {
  if (job.state !== "error") return;
  job.state = "active";
  job.canCancel = true;
  job.pct = 0;
  job.text = t("Indul...");
  run(job);
}

export function removeMerge(job: MergeJob) {
  merges.jobs = merges.jobs.filter((j) => j.id !== job.id);
}
