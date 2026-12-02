<script lang="ts">
  // Live stream: in place of the "Part to download" (a live stream has no known length).
  import { t } from "../i18n";
  import OptionRow from "./OptionRow.svelte";
  let { fromStart = $bindable(), canFromStart }: { fromStart: boolean; canFromStart: boolean } = $props();
</script>

<OptionRow title={t("Élő adás")}>
  {#snippet aside()}
    <span class="right">
      <span class="badge">● {t("ÉLŐ")}</span>
      {#if canFromStart}<label class="check"><input type="checkbox" bind:checked={fromStart} />{t("Felvétel az adás elejétől")}</label>{/if}
    </span>
  {/snippet}
  <span class="row-note">{fromStart
    ? t("A felvétel az adás elejétől indul, a már lement részt is letölti (a YouTube az adás első néhány óráját őrzi meg). Ez lassabb, mint az indítástól induló felvétel.")
    : t("A felvétel az indítástól tart, amíg az adás véget nem ér, vagy amíg le nem állítod.")}</span>
</OptionRow>

<style>
  .right { display: flex; align-items: center; gap: 12px; }
  .badge { background: var(--DANGER); color: #fff; font-size: 11px; font-weight: 700; padding: 1px 6px; border-radius: 4px; }
</style>
