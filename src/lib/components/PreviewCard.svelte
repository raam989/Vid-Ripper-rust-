<script lang="ts">
  // Preview of the fetched video: thumbnail, title and data rows; fades in when it appears.
  import type { Snippet } from "svelte";
  let { title, thumbnail = "", rows, children }: { title: string; thumbnail?: string; rows: [string, string][]; children?: Snippet } = $props();
  let broken = $state(false);
</script>

<div class="preview">
  <div class="thumb">
    {#if thumbnail && !broken}<img src={thumbnail} alt="" referrerpolicy="no-referrer" onerror={() => (broken = true)} />{/if}
  </div>
  <div class="body">
    <div class="title">{title}</div>
    {#each rows as [label, value] (label)}
      <div class="row"><span class="label">{label}:</span> <span>{value}</span></div>
    {/each}
    {@render children?.()}
  </div>
</div>

<style>
  .preview {
    display: flex; gap: 14px; align-items: flex-start; background: var(--PANEL); border: 1px solid var(--BORDER);
    border-radius: calc(var(--radius) + 4px); padding: 14px; margin-bottom: 16px; animation: appear 0.36s ease-out;
  }
  .thumb { width: 168px; height: 94px; flex: none; border-radius: var(--radius); overflow: hidden; background: var(--CHIP); }
  img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .body { min-width: 0; }
  .title { font-size: 13px; font-weight: 700; margin-bottom: 8px; overflow-wrap: anywhere; }
  .row { font-size: 12px; margin-top: 4px; }
  .label { color: var(--GREY); }
  @keyframes appear { from { opacity: 0; } }
</style>
