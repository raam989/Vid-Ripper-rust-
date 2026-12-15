<script lang="ts">
  // The card of a finished video in the Library. Collapsed: large thumbnail, title, uploader ·
  // site, upload date and length, the status on the right. Opened (without animation): the other
  // details and the buttons below.
  import { invoke } from "@tauri-apps/api/core";
  import { slide } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import { ANIMATED_CARDS, CARD_ANIM_MS } from "../experiments";
  import { app } from "../app.svelte";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { formatSize } from "../format";
  import { defaultLabel, entryFacts, formatHistoryDate, isLocal, playDefault, playEntry, relinkEntry, siteLabel, thumbSrc, type Entry } from "../history.svelte";
  import { t } from "../i18n";
  import { confirm, message } from "../dialogs.svelte";

  let {
    entry, open = false, selMode = false, selected = false, missing = false, fresh = false,
    onselect, ontoggle, ondelete,
  }: {
    entry: Entry; open?: boolean; selMode?: boolean; selected?: boolean; missing?: boolean; fresh?: boolean;
    onselect: (e: MouseEvent) => void; ontoggle: () => void; ondelete: () => void;
  } = $props();

  const title = $derived.by(() => {
    const s = entry.title || entry.name || "";
    return s.length > 120 ? s.slice(0, 119) + "…" : s;
  });
  // for a manually added file (no link) "Own file" instead of the website
  const local = $derived(isLocal(entry));
  const merged = $derived(entry.source === "merge");
  const line2 = $derived(
    [String(entry.uploader || "").split(/\s+/).join(" ").trim(), merged ? t("Összefűzött videó") : local ? t("Saját fájl") : siteLabel(entry.url)].filter(Boolean).join(" · "),
  );
  const folder = $derived(entry.folder || String(entry.path || "").replace(/[\\/][^\\/]*$/, ""));
  let broken = $state(false);
  const src = $derived(thumbSrc(entry));

  // card animation (experiments.ts): collapsed with a small image, the details slide open and
  // closed; no animation if it is turned off in Settings (card_anim) or the system has "reduce
  // motion" on. Without animation the image and the details switch at once.
  const reduced = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;
  const animMs = $derived(ANIMATED_CARDS && !reduced && app.settings.card_anim !== false ? CARD_ANIM_MS : 0);
  const small = $derived(ANIMATED_CARDS && !open);

  function click(e: MouseEvent) {
    if (selMode) onselect(e);
    else ontoggle();
  }

  /** Clicking the thumbnail starts playback (instead of a double click). In selection mode the
   *  image only selects too. */
  function thumbClick(e: MouseEvent) {
    if (selMode) return; // the card click handles it
    e.stopPropagation();
    playEntry(entry);
  }

  /** The original page opens in the browser only after asking. */
  async function openLink() {
    if (await confirm(t("Eredeti link"), t("Megnyitod az eredeti oldalt a böngészőben?"), t("Megnyitás"), t("Mégse"))) {
      openUrl(entry.url!);
    }
  }

  // the default player's name for the button (found out in the background, until then "Play
  // (default)")
  let playerName: string | null = $state(null);
  $effect(() => {
    if (open) invoke<string | null>("default_player_name", { path: entry.path }).then((n) => (playerName = n));
  });

  /** Opens on click, but not if the text was selected (by dragging): so it can still be copied. */
  function act(fn: () => void) {
    if (!window.getSelection()?.toString()) fn();
  }

  /** The file in the file manager; if it is gone, its folder, and we say so. */
  async function reveal() {
    const result = await invoke<string | null>("reveal_path", { path: entry.path });
    if (result === "folder") message("warning", t("A fájl már nem található, ezért a mappáját nyitottam meg.\n\n{x}", { x: entry.path }));
    else if (result === null) message("warning", t("Nem találom a fájlt és a mappáját sem ezen az útvonalon:\n\n{x}", { x: entry.path }));
  }
</script>

<div class="card" class:open class:sel={selMode && selected} data-entry={entry.id}
  style:--anim="{animMs}ms">
  <div class="head" role="button" tabindex="0" onclick={click}
    onkeydown={(e) => e.key === "Enter" && ontoggle()}>
    <span class="lead">
      {#if selMode}
        <span class="circle" class:on={selected}>{#if selected}✓{/if}</span>
      {:else}{open ? "▾" : "▸"}{/if}
    </span>
    <!-- clicking the image starts playback; a translucent "play" button over it shows this -->
    <div class="thumb" class:small class:playable={!selMode} role="button" tabindex="-1"
      title={selMode ? null : t("▶  Lejátszás")} onclick={thumbClick} onkeydown={() => {}}>
      {#if src && !broken}<img {src} alt="" loading="lazy" onerror={() => (broken = true)} />{/if}
      {#if !selMode}
        <span class="play" aria-hidden="true">
          <svg viewBox="0 0 24 24" width="40%" height="40%"><path d="M8 5.5v13l11-6.5z" fill="currentColor" /></svg>
        </span>
      {/if}
    </div>
    <div class="info">
      <div class="title">{title}</div>
      {#if line2}<div class="grey">{line2}</div>{/if}
      <div class="grey">{entryFacts(entry)}</div>
    </div>
    <div class="side">
      <div class="status" class:missing class:fresh={!missing && fresh}>
        {missing ? t("A fájl nem található") : fresh ? t("●  Új") : merged ? t("✓  Elkészült") : local ? t("✓  Hozzáadva") : t("✓  Letöltve")}
      </div>
      <!-- new location of a missing file: file picker (hidden in selection mode) -->
      {#if missing && !selMode}
        <button class="btn secondary sm relink" onclick={(ev) => { ev.stopPropagation(); relinkEntry(entry); }}
          onkeydown={(ev) => ev.stopPropagation()}>
          {t("Hely megadása…")}</button>
      {/if}
    </div>
  </div>
  {#if open && !selMode}
    <div class="detail" transition:slide={{ duration: animMs, easing: cubicOut }}>
      <div class="rows">
        <span class="k">{t("Fájl")}</span><span class="v">{entry.name}</span>
        <span class="k">{t("Mappa")}</span>
        <button class="v link" onclick={() => act(reveal)}>{folder}</button>
        <span class="k">{merged ? t("Elkészült") : local ? t("Hozzáadva") : t("Letöltve")}</span><span class="v">{formatHistoryDate(entry.date)}</span>
        <span class="k">{t("Fájlméret")}</span>
        <span class="v">{typeof entry.size === "number" ? formatSize(entry.size, true) : t("ismeretlen")}</span>
        <!-- a manually added file has no original link: the row is hidden -->
        {#if !local}
          <span class="k">{t("Eredeti link")}</span>
          {#if entry.url}
            <button class="v link" onclick={() => act(openLink)}>{entry.url}</button>
          {:else}<span class="v">{t("nincs mentve")}</span>{/if}
        {/if}
      </div>
      {#if missing}<div class="missing-msg">{t("A fájl nem található ezen az útvonalon.")}</div>{/if}
      <div class="acts">
        <button class="btn primary sm" onclick={() => playEntry(entry)}>{t("▶  Lejátszás")}</button>
        <button class="btn secondary sm" onclick={() => playDefault(entry)}>{defaultLabel(playerName)}</button>
        <button class="btn secondary sm danger-text" onclick={ondelete}>{t("Törlés")}</button>
      </div>
    </div>
  {/if}
</div>

<style>
  .card {
    background: var(--PANEL); border: 1px solid var(--BORDER); border-radius: calc(var(--radius) + 4px);
    margin-bottom: 8px; content-visibility: auto; contain-intrinsic-size: auto 152px;
    transition: border-color var(--anim);
  }
  .card.open, .card.sel { border-color: var(--ACCENT); }
  .head { display: flex; align-items: flex-start; padding: 12px; cursor: pointer; outline: none; }
  .lead { width: 22px; flex: none; margin-right: 10px; color: var(--GREY); font-size: 12px; text-align: center; padding-top: 2px; }
  .circle {
    display: inline-flex; width: 18px; height: 18px; border-radius: 50%; border: 2px solid var(--GREY);
    align-items: center; justify-content: center; font-size: 10px; font-weight: 700; box-sizing: border-box;
  }
  .circle.on { background: var(--ACCENT); border-color: var(--ACCENT); color: var(--ACCENT_FG); }
  .thumb {
    width: 224px; height: 126px; flex: none; margin-right: 16px; border-radius: var(--radius); overflow: hidden; background: var(--CHIP);
    /* the image size changes with an animation (experiments.ts) */
    transition: width var(--anim) cubic-bezier(0.2, 0.8, 0.2, 1), height var(--anim) cubic-bezier(0.2, 0.8, 0.2, 1);
  }
  .thumb.small { width: 112px; height: 63px; }
  .thumb { position: relative; }
  .thumb.playable { cursor: pointer; }
  /* translucent "play" button in the middle of the image, only while the cursor is over the image */
  .play {
    position: absolute; left: 50%; top: 50%; width: 48px; height: 48px; max-width: 70%; max-height: 70%;
    aspect-ratio: 1; transform: translate(-50%, -50%) scale(0.85); border-radius: 50%;
    background: rgba(0, 0, 0, 0.45); color: #fff; display: flex; align-items: center; justify-content: center;
    opacity: 0; transition: opacity 0.18s, transform 0.18s; pointer-events: none;
    backdrop-filter: blur(2px); -webkit-backdrop-filter: blur(2px);
  }
  .thumb.small .play { width: 32px; height: 32px; }
  .thumb.playable:hover .play { opacity: 1; transform: translate(-50%, -50%) scale(1); }
  img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .info { flex: 1; min-width: 0; }
  .title { font-size: 14px; font-weight: 700; overflow-wrap: anywhere; }
  .grey { color: var(--GREY); font-size: 12px; margin-top: 4px; overflow-wrap: anywhere; }
  .side { flex: none; margin-left: 12px; display: flex; flex-direction: column; align-items: flex-end; gap: 8px; }
  .relink { white-space: nowrap; }
  .status { flex: none; font-size: 12px; font-weight: 700; color: var(--GREY); white-space: nowrap; }
  .status.missing { color: var(--DANGER); }
  .status.fresh { color: var(--OK); animation: appear 0.45s ease-out; }
  @keyframes appear { from { opacity: 0; } }
  .detail { padding: 0 12px 14px 44px; }
  .rows { display: grid; grid-template-columns: auto 1fr; gap: 4px 16px; font-size: 12px; }
  .k { color: var(--GREY); }
  .v { color: var(--TEXT); overflow-wrap: anywhere; user-select: text; -webkit-user-select: text; cursor: text; }
  /* only the text is clickable, not the empty part of the row (in the grid the button must not
   * stretch to the full width) */
  .link {
    justify-self: start; max-width: 100%; background: none; border: 0; padding: 0; text-align: left;
    font: inherit; color: var(--ACCENT_TEXT); cursor: pointer;
  }
  .link:hover { text-decoration: underline; }
  .missing-msg { color: var(--DANGER); font-size: 12px; margin-top: 6px; }
  .acts { display: flex; gap: 6px; margin-top: 12px; }
</style>
