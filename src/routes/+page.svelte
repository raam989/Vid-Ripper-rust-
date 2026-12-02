<script lang="ts">
  // The app window: the sidebar on the left, the current page on the right, dialogs on top.
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { listen } from "@tauri-apps/api/event";
  import { app, boot, refreshAppearance, updateSettings } from "$lib/app.svelte";
  import { applyTheme, themeFor } from "$lib/theme";
  import { message } from "$lib/dialogs.svelte";
  import { applySpeedLimit, confirmQuit, downloads, restoreQueue } from "$lib/downloads.svelte";
  import { checkUpdate, loadVersions, UPDATE_CHECK_INTERVAL_MS } from "$lib/updates.svelte";
  import { history } from "$lib/history.svelte";
  import { explainError, extractLinks } from "$lib/format";
  import { t } from "$lib/i18n";
  import ToastStack from "$lib/components/ToastStack.svelte";
  import CommandMenu from "$lib/components/CommandMenu.svelte";
  import AboutDialog from "$lib/components/AboutDialog.svelte";
  import { initLock } from "$lib/lock.svelte";
  import { setToastAppName } from "$lib/toasts.svelte";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import ChangelogDialog from "$lib/components/ChangelogDialog.svelte";
  import DialogHost from "$lib/components/DialogHost.svelte";
  import Downloader from "$lib/pages/Downloader.svelte";
  import Library from "$lib/pages/Library.svelte";
  import Settings from "$lib/pages/Settings.svelte";

  const SYS_THEME_POLL_MS = 30_000;
  let content: HTMLElement | undefined = $state();
  let updateTimer: ReturnType<typeof setInterval> | undefined;

  // unexpected UI errors go to the log
  if (typeof window !== "undefined") {
    const report = (text: string) => invoke("log_ui_error", { message: text }).catch(() => {});
    window.addEventListener("error", (e) => report(`${e.message} (${e.filename}:${e.lineno})\n${e.error?.stack ?? ""}`));
    window.addEventListener("unhandledrejection", (e) => report(`ígéret: ${e.reason?.stack ?? String(e.reason)}`));
  }

  onMount(() => {
    // check the system theme every 30 s and when the app comes to the front
    const poll = setInterval(refreshAppearance, SYS_THEME_POLL_MS);
    const mq = matchMedia("(prefers-color-scheme: dark)");
    mq.addEventListener("change", refreshAppearance);
    window.addEventListener("focus", refreshAppearance);

    boot().then((b) => {
      // two frames later the page is drawn: now the window may appear
      requestAnimationFrame(() => requestAnimationFrame(() => invoke("app_ready")));
      setToastAppName(b.is_dev ? "Vid-Ripper Dev" : "Vid-Ripper");
      initLock(); // with a password the Library starts locked
      history.thumbDir = b.thumb_dir;
      history.entries = b.history;
      applySpeedLimit();
      restoreQueue(b.queue);
      // look for yt-dlp/deno updates in the background, at startup and every 6 hours
      loadVersions().then(() => checkUpdate());
      updateTimer = setInterval(() => checkUpdate(), UPDATE_CHECK_INTERVAL_MS);
      // a new public app version: checked once at startup, in the background
      invoke<string | null>("app_latest_release").then((v) => (app.newVersion = v));
    });
    // quitting with downloads running: ask first
    const unlisten = listen("quit-requested", askQuit);
    // Mac app menu: About and Settings… (Cmd+,)
    const unlistenMenu = listen<string>("menu", (e) => {
      if (e.payload === "about") app.dialog = "about";
      else if (e.payload === "settings") app.page = "set";
    });
    // mpv failed right away (missing system file, broken file or bad option)
    const unlistenMpv = listen<{ code: number; detail: string; stream: boolean }>("mpv-failed", (e) => {
      const { code, detail, stream } = e.payload;
      // online playback: usually yt-dlp could not fetch the video (its error is in the details); if
      // the error says nothing like that (e.g. mpv itself did not start), mpv's message is shown
      // below
      if (stream && detail) {
        const [why] = explainError(detail, app.settings.cookie_browser);
        if (!why.startsWith(t("Ismeretlen hiba történt."))) {
          message("warning", t("Az online lejátszás nem indult el.") + "\n\n" + why);
          return;
        }
      }
      let text = t("Az mpv lejátszó nem indult el rendesen (hibakód: {code}).\nHa a fájl más programban lejátszható, nézd meg, hogy az mpv teljes és friss-e.\n", { code })
        + (app.platform === "win" ? t("Windowson ehhez a videókártya friss illesztőprogramja is kell.") : "");
      // mpv's own error message (the last lines), to show the cause
      if (detail) text = t("{text}\n\nRészletek: {detail}", { text: text.trim(), detail: detail.split("\n").slice(-3).join("\n") });
      message("warning", text);
    });
    return () => {
      unlisten.then((f) => f());
      unlistenMpv.then((f) => f());
      unlistenMenu.then((f) => f());
      clearInterval(poll);
      clearInterval(updateTimer);
      mq.removeEventListener("change", refreshAppearance);
      window.removeEventListener("focus", refreshAppearance);
    };
  });

  // when the theme, the mode or the system setting changes, the colors switch at once
  $effect(() => {
    if (app.ready) applyTheme(themeFor(app.settings.style, app.settings.theme, app.platform, app.appearance));
  });

  // the theme app icon (window, taskbar, Dock on Mac), at startup and on theme change
  $effect(() => {
    if (app.ready) invoke("set_theme_icon", { style: app.settings.style });
  });

  // after a page change the new page starts at the top, or at the requested element (app.scrollTo)
  $effect(() => {
    app.page;
    content?.scrollTo(0, 0);
    const target = app.scrollTo;
    if (target) {
      app.scrollTo = null;
      requestAnimationFrame(() => document.getElementById(target)?.scrollIntoView({ block: "center" }));
    }
  });

  function onKey(e: KeyboardEvent) {
    // Cmd/Ctrl+K: open/close the search menu
    const mod = app.platform === "mac" ? e.metaKey : e.ctrlKey;
    if (mod && e.key.toLowerCase() === "k") {
      e.preventDefault();
      app.dialog = app.dialog === "search" ? null : app.dialog ?? "search";
      return;
    }
    // Cmd+, (Mac): Settings
    if (app.platform === "mac" && e.metaKey && e.key === ",") {
      e.preventDefault();
      app.page = "set";
    }
  }

  // quitting with downloads running: ask first
  async function askQuit() {
    if (await confirmQuit()) invoke("quit_app");
  }

  // ---------- dropping links ----------
  // a link (or several) dragged from the browser can be dropped anywhere on the window; browser
  // link files (.url, .webloc) or text files with links work too
  function onDragOver(e: DragEvent) {
    e.preventDefault();
    if (e.dataTransfer) e.dataTransfer.dropEffect = "copy";
  }

  async function onDrop(e: DragEvent) {
    e.preventDefault();
    const dt = e.dataTransfer;
    if (!dt) return;
    let links = extractLinks([dt.getData("text/uri-list"), dt.getData("text/plain")].join("\n"));
    if (!links.length) {
      for (const f of Array.from(dt.files)) {
        if (f.size < 1_000_000) for (const l of extractLinks(await f.text())) if (!links.includes(l)) links.push(l);
      }
    }
    if (!links.length) return;
    app.page = "dl";
    downloads.incoming = links;
  }

  function closeChangelog() {
    app.dialog = null;
    if (app.settings.seen_version !== app.version) updateSettings({ seen_version: app.version });
  }
</script>

<svelte:window onkeydown={onKey} ondragover={onDragOver} ondrop={onDrop} />

{#if app.ready}
  <div class="app">
    <Sidebar />
    <div class="main">
      <main class="content" bind:this={content}>
        <!-- all three pages always exist, only the visible one changes: so the pasted link, the fetched info or a running fetch on the Downloader survive a page change -->
        <section class="page" hidden={app.page !== "dl"}><Downloader /></section>
        <section class="page" hidden={app.page !== "hist"}><Library /></section>
        <section class="page" hidden={app.page !== "set"}><Settings /></section>
      </main>
      <ToastStack />
      {#if app.dialog === "search"}<CommandMenu onclose={() => (app.dialog = null)} />{/if}
    </div>
  </div>

  {#if app.dialog === "changelog"}<ChangelogDialog onclose={closeChangelog} />
  {:else if app.dialog === "about"}<AboutDialog onclose={() => (app.dialog = null)} />{/if}
  <DialogHost />
{/if}

<style>
  .app { display: flex; height: 100vh; }
  .main { flex: 1; min-width: 0; position: relative; display: flex; }
  .content { flex: 1; min-width: 0; overflow-y: auto; padding: 18px 28px; position: relative; }
  .page[hidden] { display: none; }
</style>
