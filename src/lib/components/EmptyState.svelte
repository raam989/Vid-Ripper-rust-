<script lang="ts">
  // Instead of an empty list: a round icon, a title and a short explanation in the middle.
  let { kind = "clock", title, hint }: { kind?: "clock" | "search" | "download"; title: string; hint: string } = $props();
</script>

<div class="empty">
  <div class="circle">
    <svg width="36" height="36" viewBox="0 0 36 36" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round">
      {#if kind === "clock"}<circle cx="18" cy="18" r="15" /><path d="M18 18V9M18 18l7 4" />
      {:else if kind === "search"}<circle cx="15" cy="15" r="10" /><path d="M23 23l8 8" />
      {:else}<path d="M18 3v23M9 18l9 9 9-9M4 34h28" />{/if}
    </svg>
  </div>
  <div class="t">{title}</div>
  <div class="h">{hint}</div>
</div>

<style>
  .empty { text-align: center; padding: 50px 30px; }
  .circle {
    width: 68px; height: 68px; border-radius: 50%; background: var(--CHIP); margin: 0 auto 22px;
    display: flex; align-items: center; justify-content: center; color: var(--GREY);
  }
  .t { font-size: 14px; font-weight: 700; margin-bottom: 8px; }
  .h { font-size: 12px; color: var(--GREY); }
</style>
