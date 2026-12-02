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
    if (links.length >= 2) {
      fetchMulti(links);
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
    const added = addJobs(specs);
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

  // the search menu's "Paste link from clipboard" item: several links separated by spaces
  $effect(() => {
    const text = downloads.paste;
    if (text === null) return;
    downloads.paste = null;
    const links = extractLinks(text);
    url = links.length >= 2 ? links.join(" ") : text.split(/\s+/).join(" ").trim();
  });

  // link(s) dragged from the browser: +page puts them in the shared store, here we fetch the info
  $effect(() => {
    const links = downloads.incoming;
    if (!links) return;
    downloads.incoming = null;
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
  <PreviewCard title={info.title || t("Névtelen videó")} thumbnail={info.thumbnail} {rows} />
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

{#if playlist}
  <PlaylistDialog title={playlist.title} entries={playlist.entries} capped={playlist.capped}
    sbLabel={sbCategories().length && playlist.entries.some((e) => isYoutubeUrl(e.url)) ? sbCheckLabel() : null}
    defaultRes={height && ["1080", "720", "480", "360"].includes(String(height)) ? String(height) : isAudio ? "audio" : "1080"}
    onresult={onPlaylist} />
{/if}

{#if info && phase === null}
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
  .status { margin: 18px 0 0 4px; color: var(--GREY); font-size: 12px; white-space: pre-wrap; }
  .ready { margin: 18px 0 0 4px; }
  .ready .label { color: var(--GREY); font-size: 11px; }
  .ready .name { font-size: 13px; font-weight: 700; margin: 2px 0 10px; overflow-wrap: anywhere; user-select: text; }
  .ready .hint { color: var(--ACCENT_TEXT); font-size: 12px; }
</style>
