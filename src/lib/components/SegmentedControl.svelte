<script lang="ts">
  // Apple-style switch: options side by side, one of them selected.
  let {
    options, value, onchange, inline = false, width = "",
  }: { options: [string, string][]; value: string; onchange: (v: string) => void; inline?: boolean; width?: string } = $props();
</script>

<div class="seg" class:inline style:width={width || null} role="radiogroup">
  {#each options as [v, label] (v)}
    <button role="radio" aria-checked={v === value} class:sel={v === value} onclick={() => v !== value && onchange(v)}>{label}</button>
  {/each}
</div>

<style>
  .seg { display: flex; background: var(--SEG_TRACK); border-radius: var(--radius); padding: 2px; margin-top: 10px; height: 32px; }
  .seg.inline { margin-top: 0; height: 30px; flex: none; }
  button {
    flex: 1; border: 0; background: none; color: var(--GREY); font: 13px var(--font); cursor: pointer;
    border-radius: calc(var(--radius) - 2px); padding: 0 12px; white-space: nowrap;
  }
  button:hover:not(.sel) { color: var(--TEXT); }
  button.sel { background: var(--SEG_SEL); color: var(--TEXT); font-weight: 700; cursor: default; }
</style>
