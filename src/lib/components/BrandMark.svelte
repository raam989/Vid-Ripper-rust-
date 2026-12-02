<script lang="ts">
  // The app title: "Vid" in the accent color, then "-Ripper"; a DEV label in the dev build.
  let { dev = false }: { dev?: boolean } = $props();
</script>

<div class="brand"><span class="vid">Vid</span>-Ripper{#if dev}<span class="dev">DEV</span>{/if}</div>

<style>
  .brand { font-size: 15px; font-weight: 700; display: flex; align-items: center; color: var(--TEXT); }
  .vid { color: var(--ACCENT); }
  .dev {
    margin-left: 6px; font-size: 9px; font-weight: 700; padding: 2px 5px; border-radius: 6px;
    background: var(--ACCENT); color: var(--ACCENT_FG); letter-spacing: 0.3px;
  }
</style>
