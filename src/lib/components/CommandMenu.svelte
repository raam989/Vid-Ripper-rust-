<script lang="ts">
  // Cmd/Ctrl+K search menu: pages, themes, actions and the history in one place, with the keyboard
  // (up, down, Enter, Esc) or the mouse. It opens over the content and does not cover the sidebar.
  import { onMount, tick } from "svelte";
  import { readText } from "@tauri-apps/plugin-clipboard-manager";
  import { app, updateSettings } from "../app.svelte";
  import { downloads } from "../downloads.svelte";
  import { fold } from "../history.svelte";
  import { addLocalFiles, history, historyLabel, matches, openEntries } from "../history.svelte";
  import { lock } from "../lock.svelte";
  import { merges } from "../merges.svelte";
  import { THEME_STYLES } from "../theme";
  import { t } from "../i18n";

  let { onclose }: { onclose: () => void } = $props();
  const MAX_ROWS = 9;
  let query = $state("");
  let index = $state(0);
  let input: HTMLInputElement | undefined = $state();
  let list: HTMLDivElement | undefined = $state();

  type Item = [string, string, () => void];
  function commands(): Item[] {
    const cmds: Item[] = [
      [t("Videó kiválasztása"), t("Letöltő"), () => (app.page = "dl")],
      [t("Könyvtár"), t("Oldal"), () => (app.page = "hist")],
      [t("Beállítások"), t("Oldal"), () => (app.page = "set")],
      [t("Link beillesztése a vágólapról"), t("Művelet"), async () => {
        app.page = "dl";
        const text = await readText().catch(() => "");
        if (text) downloads.paste = text;
      }],
      [t("Újdonságok ebben a verzióban"), t("Művelet"), () => (app.dialog = "changelog")],
    ];
    // not when locked or when the Library is turned off
    if (!lock.locked && app.settings.history_limit !== 0) {
      cmds.splice(4, 0, [t("Videó hozzáadása a Könyvtárhoz"), t("Művelet"), () => addLocalFiles()]);
      cmds.splice(5, 0, [t("Videók összefűzése…"), t("Művelet"), () => { app.page = "hist"; merges.request = true; }]);
    }
    for (const [key, label] of THEME_STYLES) cmds.push([t("Téma: {label}", { label: t(label) }), t("Téma"), () => updateSettings({ style: key })]);
    cmds.push([t("Megjelenés: Sötét"), t("Téma"), () => updateSettings({ theme: "dark" })]);
    cmds.push([t("Megjelenés: Világos"), t("Téma"), () => updateSettings({ theme: "light" })]);
    cmds.push([t("Megjelenés: Rendszer"), t("Téma"), () => updateSettings({ theme: "system" })]);
    return cmds;
  }

  const items = $derived.by(() => {
    const q = fold(query.trim());
    const out = commands().filter((c) => !q || fold(c[0]).includes(q));
    // searches the history too (not when locked)
    if (q && !lock.locked) {
      for (const e of history.entries) {
        if (out.length >= 40) break;
        if (matches(e, query.trim())) out.push([historyLabel(e), t("Előzmény"), () => openEntries([e.id])]);
      }
    }
    return out;
  });
  $effect(() => {
    query;
    index = 0;
  });

  onMount(() => input?.focus());

  async function move(step: number) {
    if (!items.length) return;
    index = Math.max(0, Math.min(items.length - 1, index + step));
    await tick();
    list?.querySelector(".sel")?.scrollIntoView({ block: "nearest" });
  }

  function run(i = index) {
    const item = items[i];
    if (!item) return;
    onclose();
    item[2]();
  }

  function key(e: KeyboardEvent) {
    if (e.key === "ArrowDown") { e.preventDefault(); move(1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); move(-1); }
    else if (e.key === "Enter") { e.preventDefault(); run(); }
    else if (e.key === "Escape") { e.preventDefault(); onclose(); }
  }
</script>

<div class="backdrop" role="presentation" onmousedown={(e) => e.target === e.currentTarget && onclose()}>
  <div class="menu" role="dialog" aria-label={t("Keresés")}>
    <div class="top">
      <span class="ico">⌕</span>
      <input bind:this={input} bind:value={query} onkeydown={key} spellcheck="false" />
      <button class="close-x" onclick={onclose} aria-label="close">×</button>
    </div>
    <div class="sep"></div>
    <div class="list" bind:this={list} style:max-height="{MAX_ROWS * 30}px">
      {#each items as [label, group], i (i)}
        <button class="row" class:sel={i === index} onmouseenter={() => (index = i)} onclick={() => run(i)}>
          <span class="label">{label}</span>{#if group}<span class="group">  ·  {group}</span>{/if}
        </button>
      {:else}
        <div class="row empty">{t("  Nincs találat").trim()}</div>
      {/each}
    </div>
    <div class="hint">{t("↑↓ választás   Enter: megnyitás   Esc: bezárás")}</div>
  </div>
</div>

<style>
  .backdrop { position: absolute; inset: 0; z-index: 60; background: rgba(0, 0, 0, 0.18); }
  .menu {
    position: absolute; left: 7%; right: 7%; top: 60px; background: var(--PANEL); border: 1px solid var(--BORDER);
    border-radius: calc(var(--radius) + 4px); padding: 12px; box-shadow: 0 20px 50px rgba(0, 0, 0, 0.35);
    animation: drop 0.16s ease-out;
  }
  @keyframes drop { from { opacity: 0; transform: translateY(-6px); } }
  .top { display: flex; align-items: center; gap: 8px; }
  .ico { color: var(--GREY); font-size: 16px; padding: 0 4px; }
  input { flex: 1; background: none; border: 0; outline: 0; color: var(--TEXT); font: 15px var(--font); padding: 4px 0; }
  .sep { height: 1px; background: var(--BORDER); margin: 8px 0; }
  .list { overflow-y: auto; }
  .row {
    display: flex; width: 100%; align-items: center; height: 30px; padding: 0 10px; border: 0; background: none;
    color: var(--TEXT); font: 13px var(--font); text-align: left; border-radius: calc(var(--radius) - 2px); cursor: pointer;
  }
  .row .label { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .row .group { color: var(--GREY); white-space: pre; flex: none; }
  .row.sel { background: var(--ACCENT); color: var(--ACCENT_FG); }
  .row.sel .group { color: var(--ACCENT_FG); opacity: 0.8; }
  .row.empty { color: var(--GREY); cursor: default; }
  .hint { color: var(--GREY); font-size: 11px; margin-top: 8px; white-space: pre; }
</style>
