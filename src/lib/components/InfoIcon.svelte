<script lang="ts">
  // Circled "i": hovering shows the explanation after half a second.
  let { text }: { text: string } = $props();
  let show = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const enter = () => { timer = setTimeout(() => (show = true), 500); };
  const leave = () => { clearTimeout(timer); show = false; };
</script>

<span class="info" role="note" onmouseenter={enter} onmouseleave={leave}>
  i
  {#if show}<span class="tip">{text}</span>{/if}
</span>

<style>
  .info {
    width: 18px; height: 18px; border-radius: 50%; border: 1.4px solid var(--GREY); color: var(--GREY);
    font-size: 10px; font-weight: 700; display: inline-flex; align-items: center; justify-content: center;
    position: relative; cursor: default; flex: none;
  }
  .info:hover { border-color: var(--TEXT); color: var(--TEXT); }
  .tip {
    position: absolute; left: 26px; top: -6px; width: 320px; z-index: 20;
    background: var(--PANEL); color: var(--TEXT); border: 1px solid var(--BORDER); padding: 9px 12px;
    font-size: 12px; font-weight: 400; line-height: 1.35; box-shadow: 0 8px 24px rgba(0, 0, 0, 0.25);
  }
</style>
