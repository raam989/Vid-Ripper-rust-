// The download queue in the UI. The download itself runs on the Rust side; we start it from here,
// and the events come on the channel.
import { Channel, invoke } from "@tauri-apps/api/core";
import { app } from "./app.svelte";
import { choose, confirm, message } from "./dialogs.svelte";
import { clock, explainError, formatSize, liveLen } from "./format";
import { t } from "./i18n";
import { showToast } from "./toasts.svelte";
import { history, nowIso, openEntries, setEntries, type Entry } from "./history.svelte";
import { lock } from "./lock.svelte";
import { activeMerges, startMerge } from "./merges.svelte";

export const MAX_JOBS = 120; // at most this many unfinished downloads in the queue

export type JobState = "waiting" | "active" | "done" | "error" | "cancelled";

export interface Job {
  id: string;
  url: string;
  sourceUrl: string;
  folder: string;
  basename: string;
  audio: boolean;
  kbps: number;
  height: number | null;
  title: string;
  uploader: string;
  thumbnail: string;
  uploadDate: string;
  duration: number | null;
  state: JobState;
  pct: number;
  text: string;
  canCancel: boolean;
  retryOk: boolean;
  path: string | null;
  error: string | null;
  /** id of the history entry of the finished download */
  entryId: string | null;
  hdr: boolean;
  /** only the selected part: [start, end] in seconds */
  clip: [number, number] | null;
  /** key of the subtitle to download ("en" or "auto:en-orig") */
  sub: string | null;
  /** for playlists the wanted subtitle language ("orig", "hu", "en"), decided at start */
  subPref: string | null;
  /** playlist video: its info is only fetched when it starts */
  lazy: boolean;
  /** for a video link found in a page: the page URL */
  referer: string | null;
  subFailed: boolean;
  /** SponsorBlock: [mode, categories], if requested */
  sponsorblock: [string, string[]] | null;
  fadeFailed: boolean;
  /** recording a live stream (from the start: YouTube only) */
  live: boolean;
  liveFromStart: boolean;
  /** while recording: seconds elapsed (sent by the Rust side); true after "Stop and save" */
  liveSecs: number;
  liveStopping: boolean;
  /** merge while downloading: the group id and the video's place in the group */
  mergeGroup: string | null;
  mergeIndex: number;
}

/** A finished part in the group (the downloaded video). */
export interface GroupPart { index: number; path: string; title: string; thumb: string | null; entryId: string | null }

/** Merge while downloading: the videos form a group; when all are done, the app joins them into one
 *  file (merges.svelte.ts). If one failed, it asks. */
export interface MergeGroup {
  id: string;
  /** name of the merged file (without extension); empty: the first video's title + " (egyben)" */
  name: string;
  keep: boolean;
  fade: number;
  folder: string;
  /** number of videos in the group (a cancelled or deleted video leaves it) */
  total: number;
  parts: GroupPart[];
  /** we are asking right now, or the user chose "Wait" */
  asking: boolean;
  waiting: boolean;
}

export interface GroupSpec { name: string; keep: boolean; fade: number; folder: string }

export type NewJob = Pick<Job, "url" | "folder" | "basename" | "audio" | "kbps" | "height" | "title" | "uploader" | "thumbnail" | "uploadDate" | "duration">
  & Partial<Pick<Job, "hdr" | "clip" | "sub" | "subPref" | "lazy" | "referer" | "sourceUrl" | "sponsorblock" | "live" | "liveFromStart" | "mergeGroup" | "mergeIndex">>;

type JobEvent =
  | { kind: "progress"; pct: number | null; speed: number | null; eta: number | null }
  | { kind: "clip"; done: number | null; total: number; secs: number }
  | { kind: "resolved"; basename: string; title: string; uploader: string; upload_date: string; duration: number | null; thumbnail: string; sub: string | null }
  | { kind: "processing"; what: string }
  | { kind: "fade"; pct: number }
  | { kind: "live"; secs: number; size: number }
  | { kind: "done"; path: string; size: number | null; sub_failed: boolean; fade_failed: boolean; thumb_failed: boolean }
  | { kind: "error"; message: string }
  | { kind: "cancelled"; removed: number };

export const downloads = $state({
  jobs: [] as Job[],
  /** the Downloader status line (e.g. "Added. 1 running, 0 waiting.") */
  status: "",
  /** links dropped on the window (the Downloader page takes them) */
  incoming: null as string[] | null,
  /** text pasted from the command menu (the Downloader puts it in the link field) */
  paste: null as string | null,
  /** merge while downloading: the groups by id */
  groups: {} as Record<string, MergeGroup>,
});

// for the notification: finished and failed downloads of the current batch
let batchOk: Job[] = [];
let batchFailed = 0;
// at startup do not save until the saved queue is restored (it would be overwritten)
let queueReady = false;
let counter = 0;

export const unfinished = (j: Job) => j.state === "waiting" || j.state === "active";
export const activeCount = () => downloads.jobs.filter((j) => j.state === "active").length;
export const waitingCount = () => downloads.jobs.filter((j) => j.state === "waiting").length;
export const ext = (job: { audio: boolean; hdr?: boolean }) => (job.audio ? ".mp3" : job.hdr ? ".mkv" : ".mp4");
export const jobName = (job: Job) => job.basename + ext(job);

function maxParallel(): number {
  const n = Number(app.settings.max_parallel);
  return Number.isInteger(n) && n >= 0 ? n : 3;
}

/** Add a download to the end of the queue. false if the queue is full. */
export function addJob(spec: NewJob): boolean {
  if (downloads.jobs.filter(unfinished).length >= MAX_JOBS) {
    message("warning", t("Legfeljebb {max_jobs} letöltés lehet a listában. Várd meg, amíg néhány elkészül.", { max_jobs: MAX_JOBS }));
    return false;
  }
  downloads.jobs.push(newJob(spec));
  pump();
  refreshQueue(true);
  return true;
}

/** Several downloads at once (playlist, several links). Skips the ones already in the queue.
 *  Returns how many were queued. */
export function addJobs(specs: NewJob[], group: GroupSpec | null = null): number {
  let room = MAX_JOBS - downloads.jobs.filter(unfinished).length;
  const fresh: Job[] = [];
  for (const spec of specs) {
    if (room <= 0) break;
    const dup = downloads.jobs.some((j) => unfinished(j) && j.url === spec.url && j.folder === spec.folder
      && j.height === spec.height && j.audio === spec.audio);
    if (dup) continue;
    fresh.push(newJob(spec));
    room--;
  }
  // merge: only if at least two videos were queued (the group is created before they start)
  if (group && fresh.length >= 2) {
    const id = `grp${Date.now()}_${++counter}`;
    fresh.forEach((j, i) => {
      j.mergeGroup = id;
      j.mergeIndex = i;
    });
    downloads.groups[id] = { id, ...group, total: fresh.length, parts: [], asking: false, waiting: false };
  }
  downloads.jobs.push(...fresh);
  const added = fresh.length;
  pump();
  refreshQueue(true);
  return added;
}

const pickLive = (spec: NewJob) => ({ live: !!spec.live, liveFromStart: !!spec.liveFromStart });

function newJob(spec: NewJob): Job {
  return {
    hdr: false, clip: null, sub: null, subPref: null, lazy: false, referer: null, sponsorblock: null,
    ...spec, sourceUrl: spec.sourceUrl || spec.url, id: `job${Date.now()}_${++counter}`, state: "waiting",
    pct: 0, text: t("Várakozik"), canCancel: true, retryOk: true, path: null, error: null, entryId: null,
    subFailed: false, fadeFailed: false, liveSecs: -1, liveStopping: false,
    mergeGroup: spec.mergeGroup ?? null, mergeIndex: spec.mergeIndex ?? 0,
    ...pickLive(spec),
  };
}

/** The shared speed limit for the Rust side. The limit is split between downloads: by the parallel
 *  setting (when unlimited, by the number running). `restart`: running downloads restart with the
 *  new limit (continuing the partial file). */
export function applySpeedLimit(restart = false) {
  const on = app.settings.speed_limit_on && Number(app.settings.speed_limit) > 0;
  const bps = on ? Math.round(Number(app.settings.speed_limit) * 1_000_000) : null;
  const max = maxParallel();
  const share = max > 0 ? max : Math.max(1, activeCount());
  const ids = restart ? downloads.jobs.filter((j) => j.state === "active" && !j.live && !j.clip && j.canCancel).map((j) => j.id) : [];
  invoke("set_speed_limit", { bytesPerSec: bps, share, restart: ids });
}

/** Start waiting downloads while there are free slots. */
export function pump() {
  const max = maxParallel();
  let running = activeCount();
  for (const job of downloads.jobs) {
    if (max && running >= max) break;
    if (job.state === "waiting") {
      startJob(job);
      running++;
    }
  }
  // with unlimited parallel downloads, each one's share depends on how many run
  if (!max) applySpeedLimit();
}

async function startJob(job: Job) {
  job.state = "active";
  job.text = t("Indul...");
  job.pct = 0;
  job.canCancel = true;
  const events = new Channel<JobEvent>();
  events.onmessage = (e) => onEvent(job, e);
  try {
    // the final (collision-free) file name comes from the Rust side
    job.basename = await invoke<string>("start_download", {
      job: {
        id: job.id, url: job.url, folder: job.folder, basename: job.basename, audio: job.audio,
        kbps: job.kbps, height: job.height, cookie_browser: app.settings.cookie_browser ?? "Nincs",
        temp_local: app.settings.temp_local !== false, temp_dir: app.settings.temp_dir ?? null,
        hdr: job.hdr, clip: job.clip, sub: job.sub, sub_pref: job.subPref, lazy: job.lazy,
        referer: job.referer, name_style: app.settings.name_style ?? "date_title",
        sponsorblock: job.sponsorblock, embed_meta: app.settings.embed_metadata !== false,
        sb_fade_before: app.settings.sb_fade_before ?? 1, sb_card: app.settings.sb_card_seconds ?? 2,
        sb_fade_after: app.settings.sb_fade_after ?? 1, sb_text: sbCardText(),
        live: job.live, live_from_start: job.liveFromStart,
      },
      events,
    });
  } catch {
    failJob(job, "", t("A kiválasztott mappa nem létezik."), false);
  }
  refreshQueue();
}

function onEvent(job: Job, e: JobEvent) {
  if (e.kind === "progress") {
    if (job.state !== "active") return;
    if (e.pct != null) job.pct = e.pct;
    const parts: string[] = [];
    if (e.pct != null) parts.push(`${e.pct.toFixed(0)}%`);
    // in the same MB as the speed limit (1 MB = 1,000,000 bytes)
    if (e.speed) parts.push(`${(e.speed / 1_000_000).toFixed(1)} MB/s`);
    if (e.eta != null) parts.push(t("még {x} mp", { x: Math.floor(e.eta) }));
    job.text = parts.length ? parts.join("  ") : t("Letöltés...");
  } else if (e.kind === "clip") {
    // for a selected part ffmpeg's progress comes from its -progress file
    if (job.state !== "active" || !job.canCancel) return;
    if (e.done != null) {
      const pct = Math.min(99, (e.done / Math.max(0.1, e.total)) * 100);
      job.pct = pct;
      job.text = t("Kijelölt rész: {pct}%  ({done} / {total})", { pct: Math.floor(pct), done: liveLen(e.done), total: liveLen(e.total) });
    } else {
      job.text = t("Kijelölt rész előkészítése... {secs} mp", { secs: e.secs });
    }
  } else if (e.kind === "resolved") {
    job.basename = e.basename;
    job.title = e.title || job.title;
    job.uploader = e.uploader || job.uploader;
    job.uploadDate = e.upload_date;
    job.duration = e.duration;
    job.thumbnail = e.thumbnail || job.thumbnail;
    job.sub = e.sub;
    job.lazy = false;
    refreshQueue();
  } else if (e.kind === "live") {
    // while recording: elapsed time and size of the files
    if (job.state !== "active" || job.liveStopping) return;
    job.liveSecs = e.secs;
    const parts = [t("● Felvétel: {elapsed}", { elapsed: clock(e.secs) })];
    if (e.size) parts.push(formatSize(e.size, true));
    if (job.liveFromStart) parts.push(t("az adás elejétől"));
    job.text = parts.join("  ·  ");
  } else if (e.kind === "fade") {
    // making the fades can take minutes, so it can be cancelled
    if (job.state !== "active") return;
    job.pct = e.pct;
    job.text = t("Áttűnések készítése: {pct}%", { pct: Math.floor(e.pct) });
    job.canCancel = true;
  } else if (e.kind === "processing") {
    if (job.state !== "active") return;
    // merging and converting can no longer be cancelled
    const what = e.what === "mp3" ? t("mp3 átalakítás") : e.what === "cut" ? t("Kivágás") : t("mp4 összefűzés");
    job.text = t("Feldolgozás ({what})...", { what });
    job.pct = 100;
    job.canCancel = false;
  } else if (e.kind === "done") {
    job.subFailed = e.sub_failed;
    job.fadeFailed = e.fade_failed;
    jobDone(job, e.path, e.size);
  } else if (e.kind === "error") {
    const [text, retryOk] = explainError(e.message, app.settings.cookie_browser);
    failJob(job, e.message, text, retryOk);
  } else if (e.kind === "cancelled") {
    job.state = "cancelled";
    job.text = t("Megszakítva");
    job.canCancel = false;
    setTimeout(() => removeJob(job), 1500);
    leaveGroup(job);
    jobFinished();
  }
}

/** Done: an entry in the history; the card goes to the top of the finished videos with a "● New"
 *  mark. If history is off ("None"), the card stays (until removed). */
async function jobDone(job: Job, path: string, size: number | null) {
  job.state = "done";
  job.pct = 100;
  job.path = path;
  job.basename = path.split(/[\\/]/).pop()!.replace(/\.[^.]+$/, "");
  // the sponsor part was still removed, only the fade was not made
  job.text = job.fadeFailed ? t("Kész, áttűnés nélkül (sima vágás)")
    : job.subFailed ? t("Kész, de a felirat nem jött le")
    : job.live && !job.liveFromStart && job.liveSecs >= 0 ? t("Kész: {x} felvétel", { x: clock(job.liveSecs) })
    : t("Kész");
  job.canCancel = false;
  batchOk.push(job);
  const entry: Partial<Entry> = {
    name: path.split(/[\\/]/).pop()!, uploader: job.uploader, path, folder: job.folder, size,
    url: job.sourceUrl || job.url, date: nowIso(),
  };
  if (job.title) entry.title = job.title;
  if (job.uploadDate) entry.upload_date = job.uploadDate;
  if (job.duration) entry.duration = job.duration;
  try {
    if (app.settings.history_limit !== 0 && job.thumbnail) {
      const thumb = await invoke<string | null>("save_thumb", { url: job.thumbnail }).catch(() => null);
      if (thumb) entry.thumb = thumb;
    }
    const list = await invoke<Entry[]>("history_add", { entry });
    setEntries(list);
    if (list.length && list[0].path === path && list[0].date === entry.date) {
      job.entryId = list[0].id;
      history.fresh.add(list[0].id);
      removeJob(job);
    }
  } finally {
    // a failure while saving the history must not block the queue either (the card then stays here)
    const gid = job.mergeGroup;
    const g = gid ? downloads.groups[gid] : null;
    if (g && !g.parts.some((p) => p.index === job.mergeIndex)) {
      g.parts.push({ index: job.mergeIndex, path, title: job.title || job.basename, thumb: entry.thumb ?? null, entryId: job.entryId });
    }
    jobFinished();
    if (gid) evaluateGroup(gid);
  }
}

/** A failed download stays in the list, where it can be retried or deleted. */
function failJob(job: Job, raw: string, text: string, retryOk: boolean) {
  job.state = "error";
  job.error = raw || text;
  job.canCancel = false;
  job.retryOk = retryOk;
  job.text = text.length <= 420 ? text : text.slice(0, 419) + "…";
  batchFailed++;
  if (app.settings.notify_popup !== false) {
    showToast({
      kind: "error", header: t("Nem sikerült a letöltés"), title: job.title || jobName(job),
      message: job.uploader, thumb: job.thumbnail, action: () => (app.page = "hist"),
    }, lock.locked);
  }
  jobFinished();
  if (job.mergeGroup) evaluateGroup(job.mergeGroup);
}

function jobFinished() {
  pump();
  refreshQueue();
  if (!downloads.jobs.some(unfinished)) allDone();
}

/** Notification and sound only when all downloads have finished. */
function allDone() {
  const ok = batchOk;
  const failed = batchFailed;
  batchOk = [];
  batchFailed = 0;
  if (!ok.length) return;
  if (ok.length === 1 && !failed) {
    downloads.status = ok[0].audio ? t("Kész, a hangfájl a kiválasztott mappába került.") : t("Kész, a videó a kiválasztott mappába került.");
  } else {
    downloads.status = t("Kész, {n_ok} letöltés elkészült.", { n_ok: ok.length });
  }
  if (app.settings.notify_sound !== false) invoke("play_done_sound");
  if (app.settings.notify_popup !== false) {
    const first = ok[0];
    let header: string, sub: string;
    if (ok.length === 1) {
      header = t("Kész a letöltés");
      sub = first.uploader || "";
    } else {
      header = t("{n_ok} letöltés elkészült", { n_ok: ok.length });
      sub = t("és még {x} videó", { x: ok.length - 1 });
    }
    if (failed) header += t(", {failed} nem sikerült", { failed });
    const ids = ok.map((j) => j.entryId).filter((x): x is string => !!x);
    showToast({ header, title: first.title || jobName(first), message: sub, thumb: first.thumbnail, action: () => openEntries(ids) }, lock.locked);
  }
}

export function cancelJob(job: Job) {
  if (job.state === "waiting") {
    job.state = "cancelled";
    removeJob(job);
    leaveGroup(job);
    jobFinished();
  } else if (job.state === "active" && job.canCancel) {
    job.text = t("Megszakítás...");
    job.canCancel = false;
    invoke("cancel", { id: job.id });
  }
}

/** Live recording: Stop and save. The recorded part is kept, then the usual processing follows. If
 *  recording has not even started (info still loading), there is nothing to save: cancel. */
export function stopLive(job: Job) {
  if (!job.live || job.state !== "active" || job.liveStopping || !job.canCancel) return;
  if (job.liveSecs < 0 && !job.liveFromStart) {
    cancelJob(job);
    return;
  }
  job.liveStopping = true;
  job.text = t("A felvétel mentése...");
  invoke("stop_live", { id: job.id });
}

export function retryJob(job: Job) {
  if (job.state !== "error" || !job.retryOk) return;
  if (downloads.jobs.filter(unfinished).length >= MAX_JOBS) {
    message("warning", t("Legfeljebb {max_jobs} letöltés lehet a sorban. Várd meg, amíg néhány elkészül.", { max_jobs: MAX_JOBS }));
    return;
  }
  batchFailed = Math.max(0, batchFailed - 1);
  // merge: after "Wait", decide again when the retry ends
  const g = job.mergeGroup ? downloads.groups[job.mergeGroup] : null;
  if (g) g.waiting = false;
  job.state = "waiting";
  job.canCancel = true;
  job.pct = 0;
  job.error = null;
  // marks of the previous run must not carry over
  job.subFailed = job.fadeFailed = job.liveStopping = false;
  job.liveSecs = -1;
  job.text = t("Várakozik");
  pump();
  refreshQueue();
}

/** Delete a failed download together with its partial files. */
export function deleteJob(job: Job) {
  if (job.state !== "error") return;
  batchFailed = Math.max(0, batchFailed - 1);
  invoke("delete_partial", { folder: job.folder, basename: job.basename, subs: !!job.sub });
  removeJob(job);
  leaveGroup(job);
}

/** Remove a finished download from the list (the file stays). */
export function dismissJob(job: Job) {
  if (job.state === "done") removeJob(job);
}

export function clearDoneJobs() {
  downloads.jobs = downloads.jobs.filter((j) => j.state !== "done");
  refreshQueue();
}

function removeJob(job: Job) {
  downloads.jobs = downloads.jobs.filter((j) => j.id !== job.id);
  refreshQueue();
}

// ---------- saving the queue ----------

/** The savable data of a download, in the Python version's format. */
function toDict(j: Job) {
  return {
    url: j.url, source_url: j.sourceUrl, height: j.height, folder: j.folder, basename: j.basename,
    audio: j.audio, kbps: j.kbps, uploader: j.uploader, title: j.title, hdr: j.hdr, clip: j.clip,
    sub: j.sub, sponsorblock: j.sponsorblock, embed_meta: app.settings.embed_metadata !== false,
    upload_date: j.uploadDate, duration: j.duration, lazy: j.lazy, sub_pref: j.subPref, referer: j.referer,
    merge_group: groupDict(j),
  };
}

/** The group's data saved with the download (with the finished parts, so it comes together again
 *  after a restart). null if the download is not in a group. */
function groupDict(j: Job) {
  const g = j.mergeGroup ? downloads.groups[j.mergeGroup] : null;
  if (!g) return null;
  return {
    id: g.id, name: g.name, keep: g.keep, fade: g.fade, total: g.total, index: j.mergeIndex,
    parts: g.parts.map((p) => ({ index: p.index, path: p.path, title: p.title, thumb: p.thumb, entry_id: p.entryId })),
  };
}

/** On every queue change: save, and tell the Rust side whether anything is still running (for quitting). */
export function refreshQueue(announce = false) {
  const open = downloads.jobs.filter(unfinished);
  invoke("set_unfinished", { count: open.length });
  // live recordings are not saved in the queue: they cannot be continued later
  if (queueReady) invoke("save_queue", { jobs: open.filter((j) => !j.live).map(toDict) });
  if (announce) {
    downloads.status = t("Hozzáadva. Most {active} fut, {waiting} vár. A Könyvtár oldalon látod az állapotukat.", { active: activeCount(), waiting: waitingCount() });
  }
}

/** At startup: the downloads left unfinished last time go back into the queue. */
export function restoreQueue(saved: any[]) {
  for (const d of saved) {
    // merge group: rebuilt from the saved data (the finished parts collected)
    const mg = d.merge_group;
    if (mg) {
      const g = downloads.groups[mg.id] ??= {
        id: mg.id, name: mg.name, keep: !!mg.keep, fade: Number(mg.fade) || 0, folder: d.folder,
        total: mg.total, parts: [], asking: false, waiting: false,
      };
      for (const p of mg.parts ?? []) {
        if (!g.parts.some((x) => x.index === p.index)) {
          g.parts.push({ index: p.index, path: p.path, title: p.title, thumb: p.thumb ?? null, entryId: p.entry_id ?? null });
        }
      }
    }
    downloads.jobs.push(newJob({
      mergeGroup: mg ? mg.id : null, mergeIndex: mg ? mg.index : 0,
      url: d.url, sourceUrl: d.source_url || d.url, folder: d.folder, basename: d.basename,
      audio: !!d.audio, kbps: d.kbps, height: d.height ?? null, title: d.title || "",
      uploader: d.uploader || "", thumbnail: "", uploadDate: d.upload_date || "", duration: d.duration ?? null,
      hdr: !!d.hdr, clip: d.clip ?? null, sub: d.sub ?? null, subPref: d.sub_pref ?? null,
      lazy: !!d.lazy, referer: d.referer ?? null, sponsorblock: d.sponsorblock ?? null,
    }));
  }
  queueReady = true;
  if (saved.length) {
    pump();
    showToast({
      header: app.isDev ? "Vid-Ripper Dev" : "Vid-Ripper",
      title: t("{n} letöltés folytatódik", { n: saved.length }),
      message: t("A legutóbb félbemaradt letöltések újra elindultak."),
      action: () => (app.page = "hist"),
    });
  }
  refreshQueue();
}

/** Before quitting: stopping downloads must no longer overwrite the saved queue. */
export function freezeQueue() {
  queueReady = false;
}

/** The SponsorBlock card text: the configured text, or the default in the app language. */
export function sbCardText(): string {
  const custom = String(app.settings.sb_card_text ?? "").trim();
  return custom || t("Kivágott tartalom");
}

let askingQuit = false;

/** Before quitting or restarting: asks if a download is running or waiting. true if we may go on;
 *  the stopping downloads then no longer overwrite the saved queue. */
export async function confirmQuit(): Promise<boolean> {
  const running = downloads.jobs.filter(unfinished).length;
  const merging = activeMerges();
  if (!running && !merging) return true;
  if (askingQuit) return false;
  askingQuit = true;
  let text = running
    ? t("Még {n_running} letöltés fut vagy vár. Ha kilépsz, ezek megszakadnak, és a következő indításkor elölről folytatódnak.\n\nBiztosan kilépsz?", { n_running: running })
    : t("Biztosan kilépsz?");
  if (merging) text += "\n\n" + t("Folyamatban lévő összefűzés: {n}. Ha kilépsz, megszakad, és nem folytatódik.", { n: merging });
  if (downloads.jobs.some((j) => j.live && j.state === "active")) {
    text += "\n\n" + t("Az élő felvételt előbb állítsd le a Leállítás és mentés gombbal, különben elveszik.");
  }
  const ok = await confirm(t("Kilépés"), text, t("Kilépés"), t("Mégse"), true);
  askingQuit = false;
  if (ok) freezeQueue();
  return ok;
}

// ---------- merge while downloading ----------

/** The video leaves its group (cancelled or deleted): one fewer is needed. */
function leaveGroup(job: Job) {
  const gid = job.mergeGroup;
  const g = gid ? downloads.groups[gid] : null;
  job.mergeGroup = null;
  if (!g) return;
  g.total = Math.max(0, g.total - 1);
  g.waiting = false;
  evaluateGroup(g.id);
}

/** When every video of the group is done: all succeeded -> merge; if one failed, ask (Merge / Wait
 *  / Cancel). While one is running or waiting, nothing happens. */
export async function evaluateGroup(id: string) {
  const g = downloads.groups[id];
  if (!g || g.asking || g.waiting) return;
  const members = downloads.jobs.filter((j) => j.mergeGroup === id && j.state !== "done");
  if (members.some(unfinished)) return;
  // a finished video joins the parts only after its thumbnail and Library entry are saved
  // (jobDone): wait until then, otherwise it would look "missing" and the group would break up
  const saving = downloads.jobs.some((j) => j.mergeGroup === id && j.state === "done" && !g.parts.some((p) => p.index === j.mergeIndex));
  if (saving) return;
  const failed = members.filter((j) => j.state === "error").length;
  const ok = g.parts.length;
  // after a restart the failed videos are not put back in the queue: these are missing
  const missing = Math.max(0, g.total - ok - failed);
  if (!failed && !missing) {
    if (ok >= 2) runGroup(g);
    else dissolveGroup(g);
    return;
  }
  if (ok < 2 && !failed) {
    dissolveGroup(g);
    return;
  }
  g.asking = true;
  let choice: number;
  if (ok >= 2) {
    choice = await choose(t("Összefűzés"),
      t("{ok}/{total} videó lejött, {bad} nem sikerült. Összefűzzem a meglévőket?\n\nHa várni szeretnél, a hibás letöltéseket újrapróbálhatod; utána újra rákérdezek.", { ok, total: g.total, bad: g.total - ok }),
      [t("Összefűzés"), t("Várok"), t("Mégse")]);
  } else {
    const c = await choose(t("Összefűzés"),
      t("Csak {ok} videó jött le a {total} közül, ez kevés az összefűzéshez. Ha a hibás letöltéseket újrapróbálod, utána összefűzöm.", { ok, total: g.total }),
      [t("Várok"), t("Mégse")]);
    choice = c === 0 ? 1 : 2;
  }
  g.asking = false;
  if (!downloads.groups[id]) return;
  if (choice === 0) runGroup(g);
  else if (choice === 1) g.waiting = true;
  else dissolveGroup(g); // Cancel (or closed): the downloaded videos stay
}

/** The group ends (without merging): the downloaded videos stay separate. */
function dissolveGroup(g: MergeGroup) {
  delete downloads.groups[g.id];
  for (const j of downloads.jobs) if (j.mergeGroup === g.id) j.mergeGroup = null;
  refreshQueue();
}

/** Start the merge with the finished parts, in the group's order. If keeping the separate videos
 *  was not asked for, they are deleted after a successful merge (from the Library too). */
function runGroup(g: MergeGroup) {
  const parts = [...g.parts].sort((a, b) => a.index - b.index);
  dissolveGroup(g);
  const paths = parts.map((p) => p.path);
  const cleanup = g.keep ? null : { paths, entryIds: parts.map((p) => p.entryId).filter((x): x is string => !!x) };
  startMerge({
    paths, titles: parts.map((p) => p.title), scale: "largest", fade: g.fade, folder: g.folder,
    name: g.name || t("{x} (egyben)", { x: parts[0].title }),
  }, parts[0].thumb, cleanup);
}
