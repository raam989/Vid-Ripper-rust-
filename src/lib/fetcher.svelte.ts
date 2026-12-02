// Fetching the video info with yt-dlp, with estimated progress. The exact progress is not
// available: it is estimated from yt-dlp's messages and the elapsed time (grows up to 90% while it
// lasts).
import { Channel, invoke } from "@tauri-apps/api/core";
import type { PlEntry } from "./components/PlaylistDialog.svelte";
import { advanceFetchPct, FETCH_CAP, type SubChoice } from "./format";
import { t } from "./i18n";

export const FETCH_STALL_SECONDS = 45;

/** What the Rust side returns about the video (ytdlp::VideoInfo). */
export interface VideoInfo {
  kind: "video" | "playlist";
  url: string;
  id: string;
  title: string;
  uploader: string;
  extractor: string;
  is_youtube: boolean;
  thumbnail: string;
  duration: number | null;
  upload_date: string;
  live_status: string;
  is_live: boolean;
  started: number | null;
  heights: number[];
  has_video: boolean;
  sizes: Record<string, [number, boolean]>;
  hdr_heights: number[];
  hdr_sizes: Record<string, [number, boolean]>;
  subs: SubChoice[];
  basename: string;
  media_url: string | null;
  entries: PlEntry[];
  capped: boolean;
}

export const fetcher = $state({ busy: false, pct: 0, stage: "", t0: 0 });

let currentId = "";
let tick: ReturnType<typeof setInterval> | undefined;
let stall: ReturnType<typeof setTimeout> | undefined;

function stopTimers() {
  clearInterval(tick);
  clearTimeout(stall);
}

/** The status line text while fetching. */
export function fetchStatus(): string {
  const secs = Math.floor((Date.now() - fetcher.t0) / 1000);
  return t("Videó adatainak lekérése: {x}%  ({fetch_stage}, {secs} mp)", { x: Math.floor(fetcher.pct), fetch_stage: fetcher.stage, secs });
}

/** Start the fetch. If it takes 45 s, `onStall` runs (it may offer a retry). On cancel (cancelFetch
 *  or a new fetch) the error text is "cancelled". */
export async function fetchVideo(link: string, onStall: () => void): Promise<VideoInfo> {
  if (currentId) cancelFetch();
  const id = (currentId = `fetch${Date.now()}`);
  Object.assign(fetcher, { busy: true, pct: 2, stage: t("Indul"), t0: Date.now() });
  stopTimers();
  // the bar moves slowly even if the site says nothing, so it is visibly alive
  tick = setInterval(() => {
    if (fetcher.pct < FETCH_CAP) fetcher.pct += (FETCH_CAP - fetcher.pct) * 0.02;
  }, 500);
  stall = setTimeout(() => id === currentId && onStall(), FETCH_STALL_SECONDS * 1000);
  const channel = new Channel<string>();
  channel.onmessage = (msg) => {
    if (id !== currentId) return;
    if (msg === "\u0001sniff") {
      // yt-dlp found no proper video: searching the page source
      fetcher.pct = Math.max(fetcher.pct, 93);
      fetcher.stage = t("Videó keresése az oldalon");
      return;
    }
    const [pct, stage] = advanceFetchPct(fetcher.pct, msg);
    fetcher.pct = Math.max(fetcher.pct, pct);
    if (stage) fetcher.stage = stage;
  };
  try {
    const info = await invoke<VideoInfo>("fetch_info", { fetchId: id, url: link, onMessage: channel });
    if (id !== currentId) throw "cancelled"; // cancelled meanwhile, drop the result
    return info;
  } catch (e) {
    throw id !== currentId ? "cancelled" : String(e);
  } finally {
    if (id === currentId) {
      currentId = "";
      fetcher.busy = false;
      stopTimers();
    }
  }
}

export function cancelFetch() {
  if (!currentId) return;
  invoke("cancel", { id: currentId });
  currentId = "";
  fetcher.busy = false;
  stopTimers();
}
