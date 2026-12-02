<script lang="ts">
  // The notifications in the bottom right corner of the content, stacked. Animation by the setting:
  // fade, slide in from the right, or none (260 ms).
  import { fade, fly } from "svelte/transition";
  import { app } from "../app.svelte";
  import { dismiss, hover, toasts, type Toast } from "../toasts.svelte";

  const DURATION = 260;
  function anim(node: Element) {
    const mode = app.settings.toast_anim;
    if (mode === "slide") return fly(node, { x: 400, duration: DURATION, opacity: 1 });
    if (mode === "none") return { duration: 0 };
    return fade(node, { duration: DURATION });
  }

  function click(toast: Toast, e: MouseEvent) {
    dismiss(toast.id);
    if (!(e.target as HTMLElement).closest(".x")) toast.action?.();
  }
</script>

<div class="stack" role="region">
  {#each toasts.items as toast (toast.id)}
    <button class="toast" class:error={toast.kind === "error"} class:clickable={!!toast.action}
      transition:anim onclick={(e) => click(toast, e)} onmouseenter={() => hover(toast.id)} onmouseleave={() => hover(null)}>
      {#if toast.thumb}
        <span class="thumb"><img src={toast.thumb} alt="" onerror={(e) => ((e.currentTarget as HTMLElement).style.display = "none")} />
          {#if toast.kind === "error"}<span class="dot"></span>{/if}</span>
      {:else}
        <span class="icon">{toast.kind === "error" ? "!" : "✓"}</span>
      {/if}
      <span class="text">
        {#if toast.header}<span class="header">{toast.header}</span>{/if}
        <span class="title">{toast.title}</span>
        {#if toast.message}<span class="message">{toast.message}</span>{/if}
      </span>
      <span class="x" aria-label="close">×</span>
    </button>
  {/each}
</div>

<style>
  .stack {
    position: absolute; right: 20px; bottom: 20px; z-index: 50; width: 360px;
    display: flex; flex-direction: column; gap: 10px; pointer-events: none;
  }
  .toast {
    pointer-events: auto; position: relative; display: flex; align-items: center; gap: 12px; text-align: left;
    background: var(--PANEL); border: 1px solid var(--BORDER); border-radius: calc(var(--radius) + 4px);
    padding: 15px 30px 15px 14px; color: var(--TEXT); font-family: var(--font); cursor: default;
    box-shadow: 0 10px 30px rgba(0, 0, 0, 0.25);
  }
  .toast.clickable { cursor: pointer; }
  .thumb { position: relative; width: 96px; height: 54px; flex: none; border-radius: var(--radius); overflow: hidden; background: var(--CHIP); }
  .thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .dot { position: absolute; right: 4px; top: 4px; width: 14px; height: 14px; border-radius: 50%; background: var(--DANGER); }
  .icon {
    width: 24px; height: 24px; border-radius: 50%; flex: none; background: var(--ACCENT); color: var(--ACCENT_FG);
    display: flex; align-items: center; justify-content: center; font-size: 12px; font-weight: 700;
  }
  .error .icon { background: var(--DANGER); color: #fff; }
  .text { display: flex; flex-direction: column; min-width: 0; }
  .header { font-size: 11px; color: var(--GREY); margin-bottom: 2px; }
  .error .header { color: var(--DANGER); }
  .title, .message {
    display: -webkit-box; -webkit-line-clamp: 2; line-clamp: 2; -webkit-box-orient: vertical; overflow: hidden; overflow-wrap: anywhere;
  }
  .title { font-size: 13px; font-weight: 700; }
  .message { font-size: 12px; color: var(--GREY); }
  .x { position: absolute; right: 12px; top: 6px; color: var(--GREY); font-size: 14px; cursor: pointer; padding: 2px 4px; }
  .x:hover { color: var(--TEXT); }
</style>
