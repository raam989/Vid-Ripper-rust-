<script lang="ts">
  // A dialog inside the app window. Esc or Cmd/Ctrl+W closes it.
  import type { Snippet } from "svelte";
  let { onclose, width = 460, children }: { onclose: () => void; width?: number; children: Snippet } = $props();
  let box: HTMLDivElement;
  $effect(() => box?.focus()); // gets the focus as soon as it appears
  function key(e: KeyboardEvent) {
    if (e.key === "Escape" || ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "w")) {
      e.preventDefault();
      e.stopPropagation();
      onclose();
    }
  }
</script>

<div class="backdrop" role="presentation" onmousedown={(e) => e.target === e.currentTarget && onclose()}>
  <div class="dialog" bind:this={box} role="dialog" aria-modal="true" tabindex="-1" onkeydown={key} style:width="{width}px">
    {@render children()}
  </div>
</div>

<style>
  .backdrop {
    position: fixed; inset: 0; background: rgba(0, 0, 0, 0.35); z-index: 100;
    display: flex; align-items: center; justify-content: center; animation: fade 0.2s ease-out;
  }
  .dialog {
    background: var(--BG); color: var(--TEXT); border: 1px solid var(--BORDER); border-radius: calc(var(--radius) + 4px);
    padding: 22px 26px; max-height: calc(100vh - 80px); display: flex; flex-direction: column; outline: none;
    box-shadow: 0 20px 60px rgba(0, 0, 0, 0.4);
  }
  @keyframes fade { from { opacity: 0; } }
</style>
