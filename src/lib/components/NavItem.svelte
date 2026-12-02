<script lang="ts">
  // A row in the left sidebar: icon, name, on the right a badge or the number of running downloads
  // with an arrow moving up and down.
  let {
    icon, text, badge = "", activity = 0, selected = false, onclick, key = "", iconSize = 14,
  }: {
    icon: string; text: string; badge?: string; activity?: number; selected?: boolean; onclick: () => void; key?: string;
    /** font size of the icon: the symbols come from different fonts and have different sizes */
    iconSize?: number;
  } = $props();
</script>

<!-- reacts on release (like ButtonRelease in the Python version) -->
<button class="nav-item" class:sel={selected} onclick={onclick} data-nav={key || null}>
  <span class="ico" style:font-size="{iconSize}px">{icon}</span>
  <span class="txt">{text}</span>
  {#if activity}
    <span class="activity"><span class="arrow">↓</span>{activity}</span>
  {:else if badge}
    <span class="badge">{badge}</span>
  {/if}
</button>

<style>
  .nav-item {
    height: 36px; width: 100%; display: flex; align-items: center; border-radius: 9px; cursor: pointer;
    padding: 0 12px 0 0; border: 0; background: none; color: var(--TEXT); font: inherit; text-align: left;
  }
  .nav-item:hover { background: color-mix(in srgb, var(--TEXT) 6%, var(--SIDEBAR)); }
  .nav-item.sel { background: var(--NAV_SEL); }
  .ico { width: 36px; text-align: center; line-height: 1; color: var(--GREY); flex: none; }
  .sel .ico { color: var(--NAV_ACCENT); }
  .txt { flex: 1; font-size: 13px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sel .txt { font-weight: 700; }
  .badge { font-size: 11px; color: var(--GREY); }
  .sel .badge { color: var(--NAV_ACCENT); }
  .activity { font-size: 12px; font-weight: 700; color: var(--ACCENT); display: flex; gap: 4px; align-items: center; }
  .sel .activity { color: var(--NAV_ACCENT); }
  .arrow { display: inline-block; font-size: 13px; animation: bob 1.2s ease-in-out infinite; }
  @keyframes bob { 0%, 100% { transform: translateY(-2.5px); } 50% { transform: translateY(2.5px); } }
</style>
