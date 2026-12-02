<script lang="ts">
  // Rounded progress bar. The value does not jump: it quickly grows to the new value (a CSS
  // transition does it).
  // for a live recording (live): a red, moving striped bar, as there is no known end
  let { value = 0, height = 6, tone = "", live = false }: { value?: number; height?: number; tone?: "" | "error"; live?: boolean } = $props();
</script>

<div class="track" style:height="{height}px">
  {#if live}
    <div class="fill live"></div>
  {:else}
    <div class="fill" class:error={tone === "error"} style:width="{Math.max(0, Math.min(100, value))}%"></div>
  {/if}
</div>

<style>
  .track { background: var(--SEG_TRACK); border-radius: 99px; overflow: hidden; width: 100%; }
  .fill { height: 100%; background: var(--ACCENT); border-radius: 99px; transition: width 0.5s cubic-bezier(0.2, 0.8, 0.2, 1); }
  .fill.error { background: var(--DANGER); }
  .fill.live {
    width: 100%; background-color: var(--DANGER);
    background-image: repeating-linear-gradient(-45deg, rgba(255, 255, 255, 0.25) 0 6px, transparent 6px 12px);
    background-size: 17px 100%; animation: stripes 1.08s linear infinite;
  }
  @keyframes stripes { from { background-position: 0 0; } to { background-position: 17px 0; } }
</style>
