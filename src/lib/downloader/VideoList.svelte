<script lang="ts" module>
  import type { VideoInfo } from "../fetcher.svelte";
  /** A video in the Downloader list: the link, and its data once they arrived. */
  export interface ListItem { key: string; url: string; info: VideoInfo | null; error: string | null }
</script>

<script lang="ts">
  // Several videos on the Downloader: after "+ Add another video" the list of videos, below it the
  // row for a new link. The order can be changed by dragging or with the arrows (this is the merge
  // order).
  import { fetcher } from "../fetcher.svelte";
  import { t } from "../i18n";
  import Card from "../components/Card.svelte";
  import ProgressBar from "../components/ProgressBar.svelte";

  let { items, meta, addUrl = $bindable(), onadd, onremove, onmove, onpaste, onclear }: {
    items: ListItem[];
    meta: (item: ListItem) => string;
    addUrl: string;
    onadd: () => void;
    onremove: (i: number) => void;
    onmove: (from: number, to: number) => void;
    onpaste: (e: ClipboardEvent) => void;
    onclear: () => void;
  } = $props();

  // the first one without data yet: its fetch is running
  const fetchingKey = $derived(items.find((i) => !i.info && !i.error)?.key ?? null);
  let broken: Record<string, boolean> = $state({});

  let dragFrom: number | null = $state(null);
  function dragStart(e: DragEvent, i: number) {
    dragFrom = i;
    // own data type: the window's link drop (+page onDrop) does not take it as a link
    e.dataTransfer?.setData("application/x-vr-merge", String(i));
    if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
  }
  function dragOver(e: DragEvent, i: number) {
    if (dragFrom === null) return;
    e.preventDefault();
    e.stopPropagation();
    if (i !== dragFrom) {
      onmove(dragFrom, i);
      dragFrom = i;
    }
  }
  function dragEnd(e?: DragEvent) {
    e?.preventDefault();
    e?.stopPropagation();
    dragFrom = null;
  }
</script>

<Card title={t("Videók ({n})", { n: items.length })}>
  {#snippet aside()}<button class="btn secondary sm" onclick={onclear}>{t("Lista ürítése")}</button>{/snippet}
  <div class="list" role="list">
    {#each items as item, i (item.key)}
      <div class="row" role="listitem" class:dragging={dragFrom === i} draggable="true"
        ondragstart={(e) => dragStart(e, i)} ondragover={(e) => dragOver(e, i)} ondrop={dragEnd} ondragend={() => dragEnd()}>
        <span class="num">{i + 1}</span>
        <div class="thumb">
          {#if item.info?.thumbnail && !broken[item.key]}
            <img src={item.info.thumbnail} alt="" referrerpolicy="no-referrer" onerror={() => (broken[item.key] = true)} />
          {/if}
        </div>
        <div class="txt">
          {#if item.info}
            <div class="title">{item.info.title || t("Névtelen videó")}</div>
            <div class="meta">{meta(item)}</div>
          {:else if item.error}
            <div class="title">{item.url}</div>
            <div class="meta err">{item.error}</div>
          {:else}
            <div class="title">{#if item.key === fetchingKey}<span class="spinner" aria-hidden="true"></span>{t("Adatok lekérése…")}{:else}{t("Várakozik")}{/if}</div>
            <div class="meta">{item.url}</div>
            {#if item.key === fetchingKey && fetcher.busy}<div class="bar"><ProgressBar value={fetcher.pct} /></div>{/if}
          {/if}
        </div>
        <button class="icon" title={t("Feljebb")} disabled={i === 0} onclick={() => onmove(i, i - 1)}>↑</button>
        <button class="icon" title={t("Lejjebb")} disabled={i === items.length - 1} onclick={() => onmove(i, i + 1)}>↓</button>
        <button class="icon" title={t("Eltávolítás")} onclick={() => onremove(i)}>✕</button>
      </div>
    {/each}
  </div>
  <div class="add">
    <div class="field">
      <input bind:value={addUrl} placeholder={t("Következő videó linkje…")} spellcheck="false" autocomplete="off"
        onpaste={onpaste} onkeydown={(e) => e.key === "Enter" && onadd()} />
    </div>
    <button class="btn secondary" disabled={!addUrl.trim()} onclick={onadd}>{t("+ Hozzáadás")}</button>
  </div>
</Card>

<style>
  .list { margin-top: 8px; }
  .row { display: flex; align-items: center; gap: 10px; padding: 8px 0; border-top: 1px solid var(--BORDER); cursor: grab; }
  .row:first-child { border-top: 0; }
  .row.dragging { opacity: 0.5; }
  .num { color: var(--GREY); width: 18px; text-align: right; flex: none; font-size: 12px; }
  .thumb { width: 80px; height: 45px; flex: none; border-radius: var(--radius); overflow: hidden; background: var(--CHIP); }
  img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .txt { flex: 1; min-width: 0; }
  .title { font-size: 13px; font-weight: 700; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { color: var(--GREY); font-size: 12px; margin-top: 2px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta.err { color: var(--DANGER); white-space: normal; }
  .bar { margin-top: 6px; }
  .icon {
    flex: none; width: 26px; height: 26px; border: 0; border-radius: var(--radius); background: none;
    color: var(--GREY); cursor: pointer; font-size: 13px;
  }
  .icon:hover:not(:disabled) { background: var(--CHIP); color: var(--TEXT); }
  .icon:disabled { opacity: 0.3; cursor: default; }
  .spinner {
    display: inline-block; width: 11px; height: 11px; border-radius: 50%; margin-right: 7px; vertical-align: -1px;
    border: 2px solid var(--ACCENT_TEXT); border-right-color: transparent; animation: spin 0.8s linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
  .add { display: flex; gap: 10px; align-items: center; margin-top: 10px; }
  .add .field { flex: 1; margin: 0; }
  .add .btn { height: 36px; }
</style>
