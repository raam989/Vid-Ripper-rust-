<script lang="ts">
  // Downloader page. Link (or several links), fetching the info, preview, resolution (HDR) or mp3,
  // selected part, subtitle, folder, file name, download; playlists and channels with the picker
  // dialog. SponsorBlock for YouTube videos, if the chosen categories have marked parts. Recording
  // for live streams (from the start of the stream too, on YouTube).
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { cancelFetch, FETCH_STALL_SECONDS, fetcher, fetchStatus, fetchVideo, type VideoInfo } from "../fetcher.svelte";
  import { app, updateSettings } from "../app.svelte";
  import { confirm, message } from "../dialogs.svelte";
  import { addJob, addJobs, downloads, unfinished } from "../downloads.svelte";
  import { formatHistoryDate, history, type Entry } from "../history.svelte";
  import { SB_CATEGORIES, sbCategories, sbCheckLabel, sbMode, sponsorSummary } from "../sponsor";
  import { anyNewer, newerList, updates } from "../updates.svelte";
  import { lock } from "../lock.svelte";
  import ClipRow from "../downloader/ClipRow.svelte";
  import FolderRow from "../downloader/FolderRow.svelte";
  import LiveRow from "../downloader/LiveRow.svelte";
  import OptionRow from "../downloader/OptionRow.svelte";
  import ResolutionRow, { AUDIO, BEST } from "../downloader/ResolutionRow.svelte";
  import SponsorRow from "../downloader/SponsorRow.svelte";
  import VideoList, { type ListItem } from "../downloader/VideoList.svelte";
  import OnOff from "../settings/OnOff.svelte";
  import PlaylistDialog, { type PlEntry, type PlResult } from "../components/PlaylistDialog.svelte";
  import { flyThumbnail } from "../fly";
  import {
    browserLabel, clipSuffix, estimateAudioSize, explainError, extractLinks, ffmpegHint,
    formatDuration, formatSize, isYoutubeUrl, normUrl, parseTimecode, subLabel, mpvHint,
  } from "../format";
  import { t } from "../i18n";
  import Card from "../components/Card.svelte";
  import PreviewCard from "../components/PreviewCard.svelte";
  import ProgressBar from "../components/ProgressBar.svelte";
  import SegmentedControl from "../components/SegmentedControl.svelte";
  import Select from "../components/Select.svelte";


  const QUALITIES = [320, 256, 192, 128];

  let url = $state("");
  let info = $state<VideoInfo | null>(null);
  let infoUrl = "";
  let resolution = $state(""); // "1080", "best" or "audio"
  let kbps = $state(192);
  // the status line is in the shared store (the end of downloads writes here too)
  let status = $derived(downloads.status);
  const setStatus = (text: string) => (downloads.status = text);
  let hdr = $state(false);
  // selected part: the full video by default
  let clipMode = $state("full");
  let clipStart = $state("0:00");
  let clipEnd = $state("");
  let subKey = $state("none");
  // SponsorBlock: the marked parts of the video (they arrive in the background), and the checkbox
  // (unticked by default)
  let sbSegments: [string, number, number][] = $state([]);
  let sbVideo = "";
  let sbWanted = $state(false);
  const sbCount = $derived(sponsorSummary(sbSegments));

  // the picker dialog of the playlist (or several links)
  let playlist: { title: string; entries: PlEntry[]; capped: boolean; multi: boolean } | null = $state(null);

  // fetching the info: progress and cancelling are in fetcher.svelte.ts
  const phase = $derived(fetcher.busy ? "fetch" : null);
  // while fetching, the status line updates every second
  $effect(() => {
    if (!fetcher.busy) return;
    const timer = setInterval(() => setStatus(fetchStatus()), 500);
    setStatus(fetchStatus());
    return () => clearInterval(timer);
  });

  const isAudio = $derived(resolution === AUDIO);
  const height = $derived(/^\d+$/.test(resolution) ? Number(resolution) : null);
  const folder = $derived(app.settings.folder as string);


  // HDR: only if the selected resolution has an HDR version (another one having it is not enough)
  const hdrHere = $derived(!!info && !isAudio && height !== null && info.hdr_heights.includes(height));
  const hdrWanted = $derived(hdr && hdrHere);
  const isLive = $derived(!!info?.is_live);
  // recording from the start of the stream works only on YouTube (yt-dlp can only do it there)
  const canFromStart = $derived(!!info && info.extractor.toLowerCase().startsWith("youtube"));
  let liveFromStart = $state(false);
  // the row only shows if there are marked parts and you are not downloading a selected part or a
  // live stream
  const sbShow = $derived(!!info && sbCount[0] > 0 && !isLive && clipMode === "full");

  /** The selected part: [start, end, error message]. For the full video [null, null, null]. */
  const clipRange = $derived.by((): [number | null, number | null, string | null] => {
    if (clipMode !== "part") return [null, null, null];
    const dur = Math.floor(info?.duration || 0);
    const start = parseTimecode(clipStart);
    let end = parseTimecode(clipEnd);
    if (start === null || end === null) return [null, null, t("Az időpontot így add meg: 1:30 vagy 1:02:30.")];
    if (dur) end = Math.min(end, dur);
    if (end <= start) return [null, null, t("A vége legyen később, mint a kezdete.")];
    if (dur && start >= dur) return [null, null, t("A videó csak {x} hosszú.", { x: formatDuration(dur) })];
    return [start, end, null];
  });

  // the file name: the Rust side gives the base by the style, the resolution, HDR and part go at
  // the end
  const readyBase = $derived.by(() => {
    if (!info) return "";
    let base = height ? `${info.basename}_${height}p` : info.basename;
    if (hdrWanted) base += "_HDR";
    const [start, end] = clipRange;
    if (start !== null && end !== null) base += clipSuffix(start, end);
    return base;
  });
  const ext = $derived(isAudio ? ".mp3" : hdrWanted ? ".mkv" : ".mp4");
  const readyName = $derived(readyBase + ext);

  const rows = $derived.by((): [string, string][] => {
    if (!info) return [];
    if (isLive) {
      const r: [string, string][] = [[t("Feltöltő"), info.uploader || t("ismeretlen")], [t("Típus"), t("Élő adás, most is megy")]];
      if (info.started) {
        const when = new Date(info.started * 1000);
        const today = when.toDateString() === new Date().toDateString();
        const p = (n: number) => String(n).padStart(2, "0");
        const time = `${p(when.getHours())}:${p(when.getMinutes())}`;
        r.push([t("Elindult"), today ? `${t("ma")} ${time}` : formatHistoryDate(`${when.getFullYear()}-${p(when.getMonth() + 1)}-${p(when.getDate())}T${time}`)]);
      }
      r.push([t("Méret"), t("a felvétel hosszától függ")]);
      return r;
    }
    const r: [string, string][] = [
      [t("Feltöltő"), info.uploader || t("ismeretlen")],
      [t("Hossz"), formatDuration(info.duration)],
    ];
    const [start, end] = clipRange;
    const part = start !== null && end !== null && info.duration ? (end - start) / info.duration : null;
    if (start !== null && end !== null && info.duration) {
      r.push([t("Kijelölt rész"), t("{x}-tól {x2}-ig", { x: start ? formatDuration(start) : "0:00", x2: formatDuration(end) })]);
    }
    if (isAudio) {
      let size = estimateAudioSize(info.duration, kbps);
      if (size && part !== null) size *= part;
      r.push([t("Becsült méret"), size ? formatSize(size, false) : t("ismeretlen")]);
      return r;
    }
    let est = height ? (hdrWanted ? info.hdr_sizes[String(height)] ?? info.sizes[String(height)] : info.sizes[String(height)]) : undefined;
    if (est && part !== null) est = [est[0] * part, false];
    if (est) r.push([est[1] ? t("Méret") : t("Becsült méret"), formatSize(est[0], est[1])]);
    else r.push([t("Becsült méret"), t("ismeretlen")]);
    return r;
  });

  // ---------- fetching the info ----------

  /** The earlier download of this link, if there is one and its file still exists. No warning when
   *  the history is off. */
  function downloadedBefore(link: string): Entry | null {
    if (app.settings.history_limit === 0 || lock.locked) return null;
    const key = normUrl(link);
    return history.entries.find((e) => e.url && normUrl(e.url) === key && !history.missing.has(e.path)) ?? null;
  }

  async function fetchInfo() {
    const link = url.trim();
    if (!link) {
      message("warning", t("Előbb másold be a videó linkjét."));
      return;
    }
    const links = extractLinks(link);
    if (links.length > LIST_PASTE_MAX) {
      fetchMulti(links);
      return;
    }
    if (links.length >= 2) {
      // a few links: they go into the Downloader list, their data are fetched one after the other
      info = null;
      infoUrl = "";
      url = "";
      resetList();
      addLinks(links);
      return;
    }
    const dup = downloadedBefore(link);
    if (dup) {
      const again = await confirm(t("Ezt már letöltötted"),
        t("Ezt a linket már letöltötted ({when}):\n\n{x}\n\nLetöltöd még egyszer?", { when: formatHistoryDate(dup.date), x: dup.name }),
        t("Letöltöm újra"), t("Mégsem"));
      if (!again) return;
    }
    info = null;
    infoUrl = "";
    resolution = "";
    try {
      fetchDone(link, await fetchVideo(link, onStall));
    } catch (e) {
      if (String(e) === "cancelled") return;
      setStatus(t("Nem sikerült lekérni a videó adatait."));
      const [text, retry] = explainError(String(e), app.settings.cookie_browser);
      offerRetry(t("A videó adatainak lekérése nem sikerült."), text, retry, fetchInfo);
    }
  }

  async function fetchDone(link: string, result: VideoInfo) {
    if (result.kind === "playlist") {
      // playlist or channel: the picker dialog, then queueing
      if (!result.entries.length) {
        setStatus(t("Nem találtam letölthető videót ezen a linken."));
        message("warning", t("Nem találtam letölthető videót ezen a linken."));
        return;
      }
      if (!(await folderExists())) return;
      setStatus(t("Lejátszási lista: {n_entries} videó.", { n_entries: result.entries.length }));
      playlist = { title: result.title || t("Lejátszási lista"), entries: result.entries, capped: result.capped, multi: false };
      return;
    }
    if (!result.heights.length && !result.has_video) {
      fetchFailed(t("Nem találtam elérhető felbontást ehhez a linkhez."));
      return;
    }
    info = result;
    infoUrl = link;
    const first = result.heights.length ? String(result.heights[0]) : result.has_video ? BEST : AUDIO;
    resolution = first;
    // new video: full video, no subtitle, no HDR
    hdr = false;
    clipMode = "full";
    clipStart = "0:00";
    clipEnd = result.duration ? formatDuration(result.duration) : "";
    subKey = "none";
    sbWanted = false;
    liveFromStart = false;
    sbSegments = [];
    sbVideo = "";
    if (result.is_youtube && result.live_status !== "is_live") {
      const vid = (sbVideo = result.id);
      invoke<[string, number, number][]>("sponsor_segments", { videoId: vid }).then((segs) => {
        if (vid === sbVideo) sbSegments = segs; // another video was fetched meanwhile
      });
    }
    setStatus("");
  }

  async function folderExists(): Promise<boolean> {
    const ok = (await invoke<string[]>("existing_dirs", { dirs: [folder] })).length > 0;
    if (!ok) message("warning", t("A kiválasztott mappa nem létezik."));
    return ok;
  }

  /** Several pasted links: they can be chosen in the picker dialog, then all go into the queue. */
  async function fetchMulti(links: string[]) {
    if (!(await folderExists())) return;
    const dups = links.filter((l) => downloadedBefore(l));
    if (dups.length) {
      const again = await confirm(t("Ezeket már letöltötted"),
        t("{n_dups} linket korábban már letöltöttél (a {n_links} közül).\n\nLetöltöd ezeket is újra?", { n_dups: dups.length, n_links: links.length }),
        t("Igen, újra is"), t("Kihagyom őket"));
      if (!again) links = links.filter((l) => !dups.includes(l));
    }
    if (!links.length) {
      setStatus(t("Minden link már le volt töltve."));
      return;
    }
    setStatus(t("{n_entries} link beillesztve.", { n_entries: links.length }));
    playlist = { title: t("Beillesztett linkek"), entries: links.map((l) => ({ url: l, title: l, uploader: "", duration: null })), capped: false, multi: true };
  }

  /** The result of the picker dialog: the ticked videos go into the queue (their info comes when they start). */
  async function onPlaylist(r: PlResult | null) {
    const wasMulti = !!playlist?.multi;
    playlist = null;
    if (!r) {
      setStatus(wasMulti ? t("A linkek letöltését elvetted.") : t("A lejátszási lista letöltését elvetted."));
      return;
    }
    const audio = r.res === "audio";
    const height = audio ? null : Number(r.res) || 720;
    if (audio && !(await invoke<{ ffmpeg: boolean }>("tool_status")).ffmpeg) {
      message("warning", t("Az mp3 készítéséhez ffmpeg kell, de nincs telepítve.\n") + ffmpegHint());
      return;
    }
    const sb: [string, string[]] | null = r.sponsorblock && sbCategories().length ? [sbMode(), [...sbCategories()]] : null;
    const specs = [];
    for (const e of r.chosen) {
      const basename = await invoke<string>("build_basename", { title: e.title, height });
      specs.push({
        url: e.url, folder, basename, audio, kbps, height, title: e.title, uploader: e.uploader || "",
        thumbnail: "", uploadDate: "", duration: e.duration, lazy: true,
        subPref: !audio && ["orig", "hu", "en"].includes(r.sub) ? r.sub : null,
        sponsorblock: sb && isYoutubeUrl(e.url) ? sb : null,
      });
    }
    // merge into one video: the merged file's name is the one given in the dialog; if empty, the
    // first video's title + " (egyben)" (known only when downloading)
    const group = r.merge ? { name: r.merge.name, keep: r.merge.keep, fade: r.merge.fade, folder } : null;
    const added = addJobs(specs, group);
    if (added < r.chosen.length) {
      message("warning", t("{added} videót tettem a sorba, a többi már szerepelt a listában, vagy betelt a sor.", { added }));
    }
    rememberFolder();
    url = "";
  }

  function rememberFolder() {
    // the folder used now goes first, without repeats, at most 5
    const list = [folder, ...(app.settings.recent_folders ?? []).filter((f: string) => f !== folder)].slice(0, 5);
    updateSettings({ recent_folders: list });
  }

  function fetchFailed(msg: string) {
    setStatus(t("Nem sikerült lekérni a videó adatait."));
    const [text, retry] = explainError(msg, app.settings.cookie_browser);
    offerRetry(t("A videó adatainak lekérése nem sikerült."), text, retry, fetchInfo);
  }

  /** After an error it asks whether to retry. It never retries by itself. */
  async function offerRetry(headline: string, text: string, retryOk: boolean, action: () => void) {
    if (retryOk) {
      if (await confirm(t("Újrapróbálkozás"), t("{headline}\n\n{text}\n\nÚjrapróbáljam?", { headline, text }))) action();
    } else {
      message("error", `${headline}\n\n${text}`);
    }
  }

  /** After 45 s: asks whether to cancel and retry. */
  async function onStall() {
    const causes = [
      t("lassú vagy megszakadt az internet"),
      t("az oldal nem válaszol"),
      t("elavult az yt-dlp (a Beállítások fülön van frissítés keresés)"),
    ];
    const browser = app.settings.cookie_browser;
    if (browser && browser !== "Nincs") causes.push(t("a(z) {x} sütijeinek beolvasása várhat egy rendszerablakra (például jelszókérésre)", { x: browserLabel(browser) }));
    const msg = t("Az adatlekérés már több mint {fetch_stall_seconds:g} másodperce tart, valami akadozik.\n\nLehetséges okok:\n", { "fetch_stall_seconds:g": FETCH_STALL_SECONDS })
      + causes.map((c) => "• " + c).join("\n") + t("\n\nMegszakítsam, és újrapróbáljam?");
    if ((await confirm(t("A lekérés elakadt"), msg)) && fetcher.busy) {
      cancelFetch();
      fetchInfo();
    }
  }

  function stopFetch() {
    cancelFetch();
    setStatus(t("Az adatok lekérését megszakítottam."));
  }

  // ---------- download ----------
  async function startDownload() {
    if (!info || !resolution) return;
    if (url.trim() !== infoUrl) {
      message("warning", t("A link megváltozott, kérd le újra a videó adatait."));
      return;
    }
    const tools = await invoke<{ ytdlp: boolean; ffmpeg: boolean }>("tool_status");
    if (!tools.ffmpeg) {
      if (isAudio) {
        message("warning", t("Az mp3 készítéséhez ffmpeg kell, de nincs telepítve.\n") + ffmpegHint());
        return;
      }
      await message("warning", t("Az ffmpeg nincs telepítve, ezért nem biztos, hogy mp4 lesz belőle.\n") + ffmpegHint());
    }
    const [start, end, clipErr] = clipRange;
    if (clipErr) {
      message("warning", clipErr);
      return;
    }
    const basename = readyBase;
    if (downloads.jobs.some((j) => unfinished(j) && j.folder === folder && j.basename === basename)) {
      message("warning", t("Ez a videó ebben a minőségben már szerepel a letöltések között."));
      return;
    }
    const exists = (await invoke<string[]>("existing_dirs", { dirs: [folder] })).length > 0;
    if (!exists) {
      message("warning", t("A kiválasztott mappa nem létezik."));
      return;
    }
    const thumbEl = document.querySelector<HTMLImageElement>(".preview .thumb img");
    const media = info.media_url; // a video link found in a page: the page is the Referer
    const added = addJob({
      url: media || infoUrl, sourceUrl: infoUrl, folder, basename, audio: isAudio, kbps, height,
      title: info.title, uploader: info.uploader, thumbnail: info.thumbnail,
      uploadDate: info.upload_date,
      duration: start !== null && end !== null ? end - start : info.duration,
      hdr: hdrWanted, clip: start !== null && end !== null ? [start, end] : null,
      sub: !isAudio && !isLive && subKey !== "none" ? subKey : null, referer: media ? infoUrl : null,
      sponsorblock: sbShow && sbWanted ? [sbMode(), [...sbCategories()]] : null,
      live: isLive, liveFromStart: isLive && liveFromStart && canFromStart,
    });
    if (!added) return;
    // the thumbnail flies on an arc to the Library row of the sidebar
    if (thumbEl) flyThumbnail(thumbEl);
    rememberFolder();
    // the UI is ready for the next link
    url = "";
    info = null;
    infoUrl = "";
    resolution = "";
  }

  // at startup: if there is no ffmpeg, we say so (without it there is no mp3, and higher quality
  // videos cannot be merged either)
  onMount(async () => {
    const tools = await invoke<{ ffmpeg: boolean }>("tool_status").catch(() => null);
    if (tools && !tools.ffmpeg && !downloads.status) {
      setStatus(t("\nFigyelem: ").trim() + " " + t("az mp3 készítéséhez és a videók összefűzéséhez ffmpeg kell, de nincs telepítve") + ".\n" + ffmpegHint());
    }
  });

  // ---------- watching without downloading ----------
  // mpv first fetches the video with yt-dlp, which can take long for a long video, and there is no
  // window until then. So the button shows "Starting the player…" until Rust reports that the
  // picture started ("playing") or mpv quit ("ended"; on error mpv-failed comes too).
  const STREAM_WAIT_MS = 120_000; // if no signal comes by then, the button resets by itself
  let streamStarting = $state(false);
  let streamTimer: ReturnType<typeof setTimeout> | undefined;
  function setStreamStarting(on: boolean) {
    streamStarting = on;
    clearTimeout(streamTimer);
    if (on) streamTimer = setTimeout(() => (streamStarting = false), STREAM_WAIT_MS);
  }
  onMount(() => {
    const un = [
      listen("stream-state", () => setStreamStarting(false)),
      listen("mpv-failed", () => setStreamStarting(false)),
    ];
    return () => {
      clearTimeout(streamTimer);
      un.forEach((p) => p.then((f) => f()));
    };
  });

  /** Online playback in mpv, with the chosen resolution, subtitle and selected part. SponsorBlock
   *  parts show as chapters; in remove mode the player skips them. */
  async function watchOnline() {
    if (!info || !resolution || streamStarting) return;
    if (url.trim() !== infoUrl) {
      message("warning", t("A link megváltozott, kérd le újra a videó adatait."));
      return;
    }
    const [start, end, clipErr] = clipRange;
    if (clipErr) {
      message("warning", clipErr);
      return;
    }
    const cats = sbCategories();
    const segments = sbShow && sbWanted
      ? sbSegments.filter(([c]) => cats.includes(c)).map(([c, s, e]) => {
          const name = t(SB_CATEGORIES.find(([k]) => k === c)?.[1] ?? c);
          return { start: s, end: e, text: t("SponsorBlock: {category} kihagyva", { category: name.toLowerCase() }), chapter: `[SponsorBlock] ${name}` };
        })
      : [];
    const media = info.media_url; // a video link found in a page: the page is the Referer
    try {
      await invoke("play_stream", {
        url: media || infoUrl, referer: media ? infoUrl : null, title: info.title || infoUrl,
        height, audio: isAudio, hdr: hdrWanted, clip: start !== null && end !== null ? [start, end] : null,
        sub: !isAudio && !isLive && subKey !== "none" ? subKey : null,
        segments, skip: sbMode() !== "mark",
      });
      setStreamStarting(true);
    } catch (e) {
      if (String(e) === "mpv") message("warning", t("Az online lejátszáshoz az mpv kell, de nincs telepítve.\n") + mpvHint());
      else message("error", t("Az online lejátszás nem indult el.") + "\n\n" + String(e));
    }
  }

  // ---------- several videos on the Downloader ----------
  // After one video the "+ Add another video" button makes a list: the videos one below the other,
  // under them the row for a new link. The resolution is common (so merging is usually fast,
  // without re-encoding); the selected part, subtitles and Watch are not available then. For a
  // merge, the name and folder of the merged video are set here. If the list shrinks to one video,
  // the single-video view comes back.
  const LIST_PASTE_MAX = 10; // more pasted links than this: the picker dialog
  const LIST_MAX = 50;
  let items: ListItem[] = $state([]);
  let addUrl = $state("");
  let itemCounter = 0;
  const listMode = $derived(items.length > 0);
  const listReady = $derived(items.filter((i) => i.info !== null));
  const listBusy = $derived(items.some((i) => !i.info && !i.error));
  let listSb = $state(false);
  let mergeOn = $state(false);
  let mergeName = $state("");
  let mergeNameEdited = $state(false);
  const defaultMergeName = $derived(listReady.length ? t("{x} (egyben)", { x: listReady[0].info!.title || t("Névtelen videó") }) : "");
  const mergeNameShown = $derived(mergeNameEdited ? mergeName : defaultMergeName);
  const mergeWanted = $derived(mergeOn && items.length >= 2);
  const keepParts = $derived(app.settings.merge_keep_parts === true);
  const fadeOn = $derived(app.settings.merge_transition === "fade");
  const fadeSecs = $derived(Number(app.settings.merge_fade_seconds ?? 1));
  const listHeights = $derived([...new Set(listReady.flatMap((i) => i.info!.heights))].sort((a, b) => b - a));
  const listHasVideo = $derived(listReady.some((i) => i.info!.has_video));
  const listSbShow = $derived(!isAudio && sbCategories().length > 0 && listReady.some((i) => i.info!.is_youtube));

  // the common resolution: if the chosen one is not in the list, the largest up to 1080p
  $effect(() => {
    if (!listMode || !listReady.length) return;
    const vals = listHeights.length ? listHeights.map(String) : listHasVideo ? [BEST] : [];
    if (resolution === AUDIO || vals.includes(resolution)) return;
    resolution = vals.find((v) => Number(v) <= 1080) ?? vals[0] ?? AUDIO;
  });

  /** The video's resolution by the common choice: the chosen one, or the nearest smaller one. */
  function itemHeight(i: VideoInfo): number | null {
    if (isAudio || height === null) return null;
    if (!i.heights.length) return height;
    const sorted = [...i.heights].sort((a, b) => b - a);
    return sorted.find((h) => h <= height!) ?? sorted[sorted.length - 1];
  }

  function itemMeta(item: ListItem): string {
    const i = item.info!;
    const parts = [i.uploader || t("ismeretlen"), formatDuration(i.duration)];
    if (isAudio) {
      parts.push(`mp3 ${kbps} kbps`);
      const size = estimateAudioSize(i.duration, kbps);
      if (size) parts.push(formatSize(size, false));
    } else {
      const h = itemHeight(i);
      if (h) parts.push(`${h}p`);
      const est = h ? i.sizes[String(h)] : undefined;
      if (est) parts.push(formatSize(est[0], est[1]));
    }
    return parts.filter(Boolean).join(" · ");
  }

  function resetList() {
    items = [];
    addUrl = "";
    mergeOn = false;
    mergeName = "";
    mergeNameEdited = false;
  }

  /** "+ Add another video": the video fetched before becomes the first item of the list. */
  function startList() {
    if (!info || isLive) return;
    const first: ListItem = { key: `it${++itemCounter}`, url: infoUrl, info, error: null };
    resetList();
    listSb = sbWanted;
    items = [first];
    url = "";
    info = null;
    infoUrl = "";
    setStatus("");
    requestAnimationFrame(() => document.querySelector<HTMLInputElement>(".add input")?.focus());
  }

  /** Links into the list (skipping the ones already there); their data are fetched one after the other. */
  async function addLinks(links: string[]) {
    const known = new Set(items.map((i) => normUrl(i.url)));
    let fresh = links.filter((l) => {
      const k = normUrl(l);
      if (known.has(k)) return false;
      known.add(k);
      return true;
    });
    const dups = fresh.filter((l) => downloadedBefore(l));
    if (dups.length) {
      const again = await confirm(t("Ezeket már letöltötted"),
        t("{n_dups} linket korábban már letöltöttél (a {n_links} közül).\n\nLetöltöd ezeket is újra?", { n_dups: dups.length, n_links: fresh.length }),
        t("Igen, újra is"), t("Kihagyom őket"));
      if (!again) fresh = fresh.filter((l) => !dups.includes(l));
    }
    const room = LIST_MAX - items.length;
    if (fresh.length > room) {
      message("warning", t("A listában legfeljebb {n} videó lehet.", { n: LIST_MAX }));
      fresh = fresh.slice(0, Math.max(0, room));
    }
    for (const l of fresh) items.push({ key: `it${++itemCounter}`, url: l, info: null, error: null });
    if (items.length === 1 && !items[0].info) {
      // only one link left: the single-video view fetches it
      const only = items[0].url;
      resetList();
      url = only;
      fetchInfo();
      return;
    }
    pumpList();
  }

  function onAdd() {
    const text = addUrl.trim();
    if (!text) return;
    const links = extractLinks(text);
    addUrl = "";
    addLinks(links.length ? links : [text]);
  }

  function removeItem(i: number) {
    const [gone] = items.splice(i, 1);
    if (gone && !gone.info && !gone.error && listFetching === gone.key) cancelFetch();
    if (items.length === 1) backToSingle();
  }

  function moveItem(from: number, to: number) {
    if (to < 0 || to >= items.length) return;
    const [x] = items.splice(from, 1);
    items.splice(to, 0, x);
  }

  /** The list shrank to one video: back to the single-video view. */
  function backToSingle() {
    const last = items[0];
    if (listFetching) cancelFetch();
    resetList();
    url = last.url;
    if (last.info) fetchDone(last.url, last.info);
    else fetchInfo();
  }

  function clearList() {
    if (listFetching) cancelFetch();
    resetList();
    setStatus("");
  }

  // fetching runs for one video at a time, in the order of the list
  let listFetching: string | null = null;
  let listRetry: string | null = null;
  async function pumpList() {
    if (listFetching) return;
    const item = items.find((i) => !i.info && !i.error);
    if (!item) return;
    const key = (listFetching = item.key);
    const find = () => items.find((i) => i.key === key);
    try {
      const r = await fetchVideo(item.url, () => onListStall(key));
      const cur = find();
      if (!cur) return;
      if (r.kind === "playlist") cur.error = t("Lejátszási lista vagy csatorna: ezt egyedül illeszd be, akkor választhatsz a videói közül.");
      else if (r.is_live) cur.error = t("Élő adás: ezt egyedül vedd fel, nem tehető a listába.");
      else if (!r.heights.length && !r.has_video) cur.error = t("Nem találtam elérhető felbontást ehhez a linkhez.");
      else cur.info = r;
    } catch (e) {
      const cur = find();
      if (cur) {
        if (String(e) !== "cancelled") cur.error = explainError(String(e), app.settings.cookie_browser)[0];
        else if (listRetry !== key) cur.error = t("Megszakítva");
      }
    } finally {
      listRetry = null;
      listFetching = null;
      if (listMode) pumpList();
    }
  }

  async function onListStall(key: string) {
    const msg = t("Az adatlekérés már több mint {fetch_stall_seconds:g} másodperce tart, valami akadozik.\n\nLehetséges okok:\n", { "fetch_stall_seconds:g": FETCH_STALL_SECONDS })
      + [t("lassú vagy megszakadt az internet"), t("az oldal nem válaszol")].map((c) => "• " + c).join("\n") + t("\n\nMegszakítsam, és újrapróbáljam?");
    if ((await confirm(t("A lekérés elakadt"), msg)) && listFetching === key) {
      listRetry = key;
      cancelFetch();
    }
  }

  async function downloadList() {
    if (listBusy) {
      message("warning", t("Várd meg, amíg minden videó adatai megérkeznek."));
      return;
    }
    const ready = listReady;
    if (!ready.length) return;
    const bad = items.length - ready.length;
    if (bad && !(await confirm(t("Hibás linkek"), t("{n} linket nem sikerült lekérni, ezek kimaradnak. Folytatod?", { n: bad })))) return;
    const merging = mergeWanted && ready.length >= 2;
    const name = mergeNameShown.trim();
    if (merging && !name) {
      message("warning", t("Add meg az összefűzött videó nevét."));
      return;
    }
    const tools = await invoke<{ ffmpeg: boolean }>("tool_status");
    if (!tools.ffmpeg && (isAudio || merging)) {
      message("warning", (isAudio ? t("Az mp3 készítéséhez ffmpeg kell, de nincs telepítve.\n") : t("Az összefűzéshez ffmpeg kell, de nem található.") + "\n") + ffmpegHint());
      return;
    }
    if (!(await folderExists())) return;
    const sb: [string, string[]] | null = listSbShow && listSb ? [sbMode(), [...sbCategories()]] : null;
    const specs = ready.map(({ url: link, info: i }) => {
      const v = i!;
      const h = itemHeight(v);
      const media = v.media_url; // a video link found in the page: the page is the Referer
      return {
        url: media || link, sourceUrl: link, referer: media ? link : null, folder,
        basename: h ? `${v.basename}_${h}p` : v.basename, audio: isAudio, kbps, height: h,
        title: v.title, uploader: v.uploader, thumbnail: v.thumbnail, uploadDate: v.upload_date, duration: v.duration,
        sponsorblock: sb && v.is_youtube ? sb : null,
      };
    });
    const group = merging ? { name, keep: keepParts, fade: fadeOn ? fadeSecs : 0, folder } : null;
    const thumbEl = document.querySelector<HTMLImageElement>(".list .thumb img");
    const added = addJobs(specs, group);
    if (!added) {
      message("warning", t("Ezek a videók már szerepelnek a letöltések között."));
      return;
    }
    if (added < specs.length) {
      message("warning", t("{added} videót tettem a sorba, a többi már szerepelt a listában, vagy betelt a sor.", { added }));
    }
    if (thumbEl) flyThumbnail(thumbEl);
    rememberFolder();
    resetList();
  }

  function setFade(v: string) {
    const n = Number(v.replace(",", "."));
    if (Number.isFinite(n)) updateSettings({ merge_fade_seconds: Math.min(5, Math.max(0.2, Math.round(n * 10) / 10)) });
  }

  // ---------- paste and drop ----------
  /** If the clipboard has several links (one per line), all go into the field, separated by spaces. */
  function onPaste(e: ClipboardEvent) {
    const text = e.clipboardData?.getData("text") ?? "";
    const links = extractLinks(text);
    if (links.length >= 2) {
      e.preventDefault();
      url = links.join(" ");
    }
  }

  /** In the list's new link field: several links in one line, separated by spaces. */
  function onListPaste(e: ClipboardEvent) {
    const links = extractLinks(e.clipboardData?.getData("text") ?? "");
    if (links.length >= 2) {
      e.preventDefault();
      addUrl = links.join(" ");
    }
  }

  // the search menu's "Paste link from clipboard" item: several links separated by spaces
  $effect(() => {
    const text = downloads.paste;
    if (text === null) return;
    downloads.paste = null;
    const links = extractLinks(text);
    const joined = links.length >= 2 ? links.join(" ") : text.split(/\s+/).join(" ").trim();
    if (listMode) addUrl = joined;
    else url = joined;
  });

  // link(s) dragged from the browser: +page puts them in the shared store, here we fetch the info
  $effect(() => {
    const links = downloads.incoming;
    if (!links) return;
    downloads.incoming = null;
    if (listMode) {
      addLinks(links);
      return;
    }
    if (phase !== null) {
      message("warning", t("Várd meg, amíg az előző videó adatai megérkeznek, utána húzd be újra a linket."));
      return;
    }
    url = links.join(" ");
    fetchInfo();
  });
</script>

<h1>{t("Videó kiválasztása")}</h1>
<p class="sub">{t("Másold be a videó linkjét, vagy több linket soronként.")}</p>

{#if anyNewer() && !updates.busy}
  <!-- new yt-dlp or deno: a click scrolls to the update card in Settings -->
  <button class="banner" onclick={() => { app.scrollTo = "ytdlp-card"; app.page = "set"; }}>
    {t("⚠  Frissítés érhető el ({list}), telepítsd a Beállításokban.", { list: newerList() })}</button>
{/if}

{#if listMode}
  <VideoList {items} meta={itemMeta} bind:addUrl onadd={onAdd} onremove={removeItem} onmove={moveItem}
    onpaste={onListPaste} onclear={clearList} />

  <Card>
    <ResolutionRow heights={listHeights} hasVideo={listHasVideo} bind:resolution bind:hdr hdrHere={false} ready={listReady.length > 0} />
    {#if isAudio}
      <OptionRow title={t("Hangminőség")}>
        {#snippet aside()}
          <SegmentedControl inline width="340px" value={String(kbps)} onchange={(v) => (kbps = Number(v))}
            options={QUALITIES.map((q): [string, string] => [String(q), `${q} kbps`])} />
        {/snippet}
      </OptionRow>
    {/if}
    {#if listSbShow}
      <OptionRow title={t("SponsorBlock")}>
        {#snippet aside()}<label class="check"><input type="checkbox" bind:checked={listSb} />{sbCheckLabel()}</label>{/snippet}
        <span class="row-note">{t("A YouTube videóknál, ahol van jelölt rész.")}</span>
      </OptionRow>
    {/if}
    {#if items.length >= 2}
      <OptionRow title={t("Összefűzés egy videóba")}>
        {#snippet aside()}<OnOff value={mergeOn} onchange={(v) => (mergeOn = v)} />{/snippet}
        <span class="row-note">{t("A videók letöltés után egy fájlba kerülnek, a listában látható sorrendben. Minden videó egy fejezet lesz a címével.")}</span>
      </OptionRow>
    {/if}
    {#if mergeWanted}
      <div class="merge-opts">
        <OptionRow title={t("Az összefűzött videó neve")}>
          {#snippet aside()}
            <div class="name-field">
              <label class="field"><input value={mergeNameShown} spellcheck="false"
                oninput={(e) => { mergeName = (e.currentTarget as HTMLInputElement).value; mergeNameEdited = true; }} /></label>
              <span class="unit">{isAudio ? ".mp3" : ".mp4"}</span>
            </div>
          {/snippet}
        </OptionRow>
        <FolderRow />
        <OptionRow title={t("Átmenet a videók között")}>
          {#snippet aside()}
            <div class="inline">
              {#if fadeOn}
                <label class="field secs"><input type="number" min="0.2" max="5" step="0.1" value={fadeSecs}
                  onchange={(e) => setFade((e.currentTarget as HTMLInputElement).value)} /></label>
                <span class="unit">{t("mp")}</span>
              {/if}
              <SegmentedControl inline width="220px" value={fadeOn ? "fade" : "none"} onchange={(v) => updateSettings({ merge_transition: v })}
                options={[["none", t("Nincs")], ["fade", t("Elsötétülés")]]} />
            </div>
          {/snippet}
        </OptionRow>
        <OptionRow title={t("Különálló videók megtartása")}>
          {#snippet aside()}<OnOff value={keepParts} onchange={(v) => updateSettings({ merge_keep_parts: v })} />{/snippet}
        </OptionRow>
      </div>
    {:else}
      <FolderRow />
    {/if}
  </Card>

  <div class="actions">
    <button class="btn primary lg wide" disabled={!listReady.length || listBusy} onclick={downloadList}>
      {mergeWanted ? t("↓  Letöltés és összefűzés") : t("↓  Mind letöltése ({n})", { n: listReady.length })}</button>
  </div>
{:else}
<Card title={t("Videó linkje")}>
  <div class="link-row">
    <div class="field">
      <input bind:value={url} placeholder="https://…" spellcheck="false" autocomplete="off" onpaste={onPaste}
        onkeydown={(e) => e.key === "Enter" && phase !== "fetch" && fetchInfo()} />
      {#if url}<button class="clear" onclick={() => (url = "")} aria-label="clear">✕</button>{/if}
    </div>
    <button class="btn secondary" disabled={phase === "fetch"} onclick={fetchInfo}>{t("Videó adatai")}</button>
  </div>
  {#if phase === "fetch"}<div class="fetch-bar"><ProgressBar value={fetcher.pct} /></div>{/if}
</Card>

{#if info}
  <PreviewCard title={info.title || t("Névtelen videó")} thumbnail={info.thumbnail} {rows}>
    {#if !isLive && phase === null}
      <button class="more" onclick={startList} title={t("Több videó letöltése, vagy összefűzésük egy videóba")}>
        <span class="plus" aria-hidden="true"><svg viewBox="0 0 12 12"><path d="M6 1.5v9M1.5 6h9" /></svg></span>{t("Még egy videó")}</button>
    {/if}
  </PreviewCard>
{/if}
<Card>
  <ResolutionRow heights={info?.heights ?? []} hasVideo={!!info?.has_video} bind:resolution bind:hdr
    hdrHere={hdrHere && !isLive} ready={!!info} />
  {#if isAudio}
    <OptionRow title={t("Hangminőség")}>
      {#snippet aside()}
        <SegmentedControl inline width="340px" value={String(kbps)} onchange={(v) => (kbps = Number(v))}
          options={QUALITIES.map((q): [string, string] => [String(q), `${q} kbps`])} />
      {/snippet}
    </OptionRow>
  {/if}
  {#if info?.duration && !isLive}<ClipRow bind:mode={clipMode} bind:start={clipStart} bind:end={clipEnd} range={clipRange} />{/if}
  {#if info?.subs.length && !isAudio && !isLive}
    <OptionRow title={t("Feliratok letöltése")}>
      {#snippet aside()}
        <Select width="280px" value={subKey} onchange={(v) => (subKey = v)}
          options={[["none", t("Nincs")], ...info!.subs.map((c): [string, string] => [c.key, subLabel(c)])]} />
      {/snippet}
    </OptionRow>
  {/if}
  {#if isLive}<LiveRow bind:fromStart={liveFromStart} {canFromStart} />{/if}
  {#if sbShow}<SponsorRow bind:wanted={sbWanted} segments={sbSegments} />{/if}
  <FolderRow />
</Card>

<div class="actions">
  {#if phase === "fetch"}<button class="btn secondary lg cancel" onclick={stopFetch}>{t("Megszakítás")}</button>{/if}
  <button class="btn secondary lg watch" disabled={!info || !resolution} aria-busy={streamStarting} onclick={watchOnline}
    title={t("Lejátszás az mpv-ben, letöltés nélkül")}>
    {#if streamStarting}<span class="spinner" aria-hidden="true"></span>{t("Indul…")}{:else}{t("▶  Megtekintés")}{/if}
  </button>
  <button class="btn primary lg big" disabled={!info || !resolution} onclick={startDownload}>{isLive ? t("●  Felvétel indítása") : t("↓  Letöltés")}</button>
</div>

{/if}

{#if playlist}
  <PlaylistDialog title={playlist.title} entries={playlist.entries} capped={playlist.capped}
    sbLabel={sbCategories().length && playlist.entries.some((e) => isYoutubeUrl(e.url)) ? sbCheckLabel() : null}
    defaultRes={height && ["1080", "720", "480", "360"].includes(String(height)) ? String(height) : isAudio ? "audio" : "1080"}
    mergeName={playlist.multi ? "" : t("{x} (egyben)", { x: playlist.title })} onresult={onPlaylist} />
{/if}

{#if listMode}
  {#if mergeWanted && mergeNameShown.trim()}
    <div class="ready">
      <div class="label">{t("Mentés ezen a néven")}</div>
      <div class="name">{mergeNameShown.trim()}{isAudio ? ".mp3" : ".mp4"}</div>
      <div class="hint">{t("Előbb mind a {n} videó letöltődik, utána összefűzöm őket.", { n: items.length })}{keepParts ? "" : " " + t("A Könyvtárba csak az összefűzött videó kerül.")}</div>
    </div>
  {:else if listReady.length}
    <p class="hint-line">{t("A videók a választott mappába töltődnek le, mindegyik külön fájlba.")}</p>
  {/if}
{:else if info && phase === null}
  <div class="ready">
    <div class="label">{t("Mentés ezen a néven")}</div>
    <div class="name">{readyName}</div>
    <div class="hint">{streamStarting ? t("A lejátszó hamarosan megnyílik. Hosszú videónál a lekérés eltarthat egy ideig.") : isLive ? t("Válassz felbontást, majd nyomd meg a Felvétel indítása gombot.") : t("Válassz felbontást, majd nyomd meg a Letöltés gombot, vagy nézd meg letöltés nélkül.")}</div>
  </div>
{:else if status}
  <p class="status">{status}</p>
{/if}

<style>
  .link-row { display: flex; gap: 10px; align-items: center; margin-top: 10px; }
  .link-row .field { flex: 1; margin: 0; }
  .link-row .btn { height: 36px; }
  .fetch-bar { margin-top: 10px; }
  .clear { color: var(--GREY); cursor: pointer; padding: 0 4px; background: none; border: 0; font-size: 13px; }
  .clear:hover { color: var(--TEXT); }
  .banner {
    display: block; width: 100%; text-align: left; margin: -8px 0 16px; padding: 10px 14px; cursor: pointer;
    background: var(--DANGER); color: #fff; border: 0; border-radius: var(--radius); font: 700 12px var(--font);
  }
  .banner:hover { filter: brightness(1.08); }
  .actions { display: flex; justify-content: flex-end; gap: 10px; margin: 18px 0 0; }
  .big { width: 200px; }
  .watch { width: 160px; display: inline-flex; align-items: center; justify-content: center; gap: 8px; }
  .watch[aria-busy="true"] { cursor: progress; }
  .spinner {
    width: 13px; height: 13px; border-radius: 50%; flex: none;
    border: 2px solid currentColor; border-right-color: transparent; animation: spin 0.8s linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
  .cancel { width: 130px; font-weight: 400; }
  .wide { min-width: 200px; }
  .more {
    display: inline-flex; align-items: center; gap: 8px; margin-top: 12px; padding: 0; border: 0; background: none;
    color: var(--ACCENT_TEXT); font: 700 13px var(--font); cursor: pointer;
  }
  .more:hover { filter: brightness(1.15); }
  .plus {
    width: 24px; height: 24px; border-radius: 50%; background: var(--ACCENT); color: var(--ACCENT_FG);
    display: grid; place-items: center; flex: none; transition: transform 0.15s ease;
  }
  /* the "+" is drawn (not a character), so it is always exactly in the middle of the circle */
  .plus svg { width: 11px; height: 11px; stroke: currentColor; stroke-width: 2; stroke-linecap: round; fill: none; }
  .more:hover .plus { transform: scale(1.08); }
  .merge-opts { margin-left: 14px; padding-left: 14px; border-left: 2px solid var(--BORDER); }
  .merge-opts :global(.opt:first-child) { border-top: 1px solid var(--BORDER); padding-top: 12px; }
  .name-field { display: flex; align-items: center; gap: 8px; flex: 1; max-width: 400px; }
  .name-field .field { flex: 1; height: 32px; }
  .inline { display: flex; align-items: center; gap: 8px; }
  .secs { width: 70px; height: 32px; }
  .unit { color: var(--GREY); font-size: 12px; }
  .hint-line { margin: 18px 0 0 4px; color: var(--ACCENT_TEXT); font-size: 12px; }
  .status { margin: 18px 0 0 4px; color: var(--GREY); font-size: 12px; white-space: pre-wrap; }
  .ready { margin: 18px 0 0 4px; }
  .ready .label { color: var(--GREY); font-size: 11px; }
  .ready .name { font-size: 13px; font-weight: 700; margin: 2px 0 10px; overflow-wrap: anywhere; user-select: text; }
  .ready .hint { color: var(--ACCENT_TEXT); font-size: 12px; }
</style>
