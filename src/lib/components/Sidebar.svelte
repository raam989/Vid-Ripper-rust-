<script lang="ts">
  // Left sidebar: title, MENU, Downloader / Library / Settings, and at the bottom What's new,
  // Search, Ko-fi and the version.
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { app, type Page } from "../app.svelte";
  import { t } from "../i18n";
  import { activeCount } from "../downloads.svelte";
  import { lock } from "../lock.svelte";
  import BrandMark from "./BrandMark.svelte";
  import NavItem from "./NavItem.svelte";

  const SUPPORT_URL = "https://ko-fi.com/twosix989";
  const RELEASES_PAGE = "https://github.com/raam989/Vid-Ripper-rust-/releases/latest";
  const CREDIT = "app by 2six";

  // [page, icon, name, icon size]: at 14 px the ⚙ (from the Menlo font on Mac) is much smaller than
  // the other two, so it gets a larger size to look the same (measured with CoreText)
  const items: [Page, string, string, number][] = [
    ["dl", "⬇", "Letöltő", 14],
    ["hist", "▶︎", "Könyvtár", 14],
    ["set", "⚙", "Beállítások", 18],
  ];
  const showNews = $derived(app.settings.seen_version !== app.version);
</script>

<aside class="sidebar">
  <div class="brand"><BrandMark dev={app.isDev} /></div>
  <div class="group-title">{t("KEZELŐ")}</div>
  <nav>
    {#each items as [key, icon, text, iconSize] (key)}
      <NavItem {key} {icon} {iconSize} text={t(text)} selected={app.page === key} onclick={() => (app.page = key)}
        activity={key === "hist" && !lock.locked ? activeCount() : 0} />
    {/each}
  </nav>
  <div class="spacer"></div>
  {#if showNews}
    <button class="news" onclick={() => (app.dialog = "changelog")}>{t("●  Újdonságok ebben a verzióban")}</button>
  {/if}
  <div class="bottom">
    <NavItem icon="⌕" text={t("Keresés")} badge={app.platform === "mac" ? "⌘K" : t("Ctrl+K")}
      onclick={() => (app.dialog = app.dialog === "search" ? null : "search")} />
    <!-- new public version: a click opens the releases page (only if there is a newer one) -->
    {#if app.newVersion}
      <button class="btn primary kofi" onclick={() => openUrl(RELEASES_PAGE)}>{"↓  " + t("Új verzió érhető el")}</button>
    {/if}
    <button class="btn secondary kofi" onclick={() => openUrl(SUPPORT_URL)}>{t("♥  Ko-fi támogatás")}</button>
    <div class="version">v.{app.version}<br />{CREDIT}</div>
  </div>
</aside>

<style>
  .sidebar {
    width: 220px; flex: none; background: var(--SIDEBAR); border-right: 1px solid var(--BORDER);
    display: flex; flex-direction: column; padding-bottom: 14px;
  }
  .brand { padding: 22px 18px 20px 20px; }
  .group-title { margin: 0; padding: 0 20px 6px; }
  nav { padding: 0 10px; display: flex; flex-direction: column; gap: 2px; }
  .spacer { flex: 1; }
  .news {
    margin: 0 14px 10px; padding: 5px 10px; font: 11px var(--font); color: var(--ACCENT_TEXT); text-align: left;
    background: var(--PANEL); border: 1px solid var(--BORDER); cursor: pointer; white-space: pre-wrap;
  }
  .news:hover { text-decoration: underline; }
  .bottom { display: flex; flex-direction: column; align-items: center; padding: 0 10px; gap: 10px; }
  .kofi { width: 184px; }
  .version { color: var(--GREY); font-size: 10px; text-align: center; line-height: 1.45; }
</style>
