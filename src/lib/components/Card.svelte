<script lang="ts">
  // A card with the PANEL background and a border, its corners 4 px rounder than the buttons'. A
  // control can go on the right of the title row (`aside`, e.g. an On/Off switch), as in the Python
  // version.
  import type { Snippet } from "svelte";
  import InfoIcon from "./InfoIcon.svelte";
  let { title = "", info = "", aside, children }: { title?: string; info?: string; aside?: Snippet; children?: Snippet } = $props();
</script>

<div class="card">
  {#if title}
    <div class="card-head">
      <span class="title">{title}{#if info}<InfoIcon text={info} />{/if}</span>
      {#if aside}{@render aside()}{/if}
    </div>
  {/if}
  {@render children?.()}
</div>

<style>
  .card {
    background: var(--PANEL); border: 1px solid var(--BORDER); border-radius: calc(var(--radius) + 4px);
    padding: 14px 18px; margin-bottom: 12px;
  }
  .card-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; min-height: 22px; }
  .title { display: flex; align-items: center; gap: 8px; font-size: 14px; font-weight: 700; }
</style>
