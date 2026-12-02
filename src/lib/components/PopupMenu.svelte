<script lang="ts" module>
  /** A menu item: a selectable item, a grey group title or a separator line. */
  export type MenuItem =
    | { kind: "item"; label: string; value: string; checked?: boolean }
    | { kind: "header"; label: string }
    | { kind: "sep" };
</script>

<script lang="ts">
  // Popup menu under the button (the Downloader's "Other ▾" resolutions, the Library's View menu).
  // Clicking outside or Esc closes it.
  let { items, onpick, onclose, align = "left", top = 36 }:
    { items: MenuItem[]; onpick: (value: string) => void; onclose: () => void; align?: "left" | "right"; top?: number } = $props();
  const checks = $derived(items.some((i) => i.kind === "item" && i.checked !== undefined));
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />
<div class="backdrop" role="presentation" onclick={onclose}></div>
<div class="menu" class:right={align === "right"} class:checks style:top="{top}px">
  {#each items as item, i (i)}
    {#if item.kind === "header"}<div class="head">{item.label}</div>
    {:else if item.kind === "sep"}<div class="sep"></div>
    {:else}<button class:on={item.checked} onclick={() => { onpick(item.value); onclose(); }}>{item.label}</button>{/if}
  {/each}
</div>

<style>
  .backdrop { position: fixed; inset: 0; z-index: 29; }
  .menu {
    position: absolute; left: 0; z-index: 30; background: var(--PANEL); border: 1px solid var(--BORDER);
    border-radius: var(--radius); padding: 4px; min-width: 120px; display: flex; flex-direction: column;
    box-shadow: 0 8px 24px rgba(0, 0, 0, 0.25);
  }
  .menu.right { left: auto; right: 0; }
  button {
    background: none; border: 0; color: var(--TEXT); font: 13px var(--font); text-align: left; padding: 6px 10px;
    border-radius: calc(var(--radius) - 2px); cursor: pointer; position: relative; white-space: nowrap;
  }
  .checks button { padding-left: 26px; }
  button.on::before { content: "✓"; position: absolute; left: 9px; }
  button:hover { background: var(--ACCENT); color: var(--ACCENT_FG); }
  .head { color: var(--GREY); font-size: 11px; padding: 6px 10px 2px; }
  .sep { height: 1px; background: var(--BORDER); margin: 4px 0; }
</style>
