<script lang="ts">
  // A row of the Downloader's options card: the label on the left, the control on the right
  // (`aside`), the row content below if needed.
  import type { Snippet } from "svelte";
  let { title, aside, children }: { title: string; aside?: Snippet; children?: Snippet } = $props();
</script>

<div class="opt">
  <div class="head"><span>{title}</span>{#if aside}{@render aside()}{/if}</div>
  {@render children?.()}
</div>

<style>
  .opt { padding: 12px 0; border-top: 1px solid var(--BORDER); }
  .opt:first-child { border-top: 0; padding-top: 2px; }
  .head { display: flex; align-items: center; justify-content: space-between; gap: 16px; min-height: 30px; }
  .opt :global(.field) { margin: 0; }
  .opt :global(.row-note) { display: block; margin-top: 6px; color: var(--GREY); font-size: 12px; }
</style>
