<script lang="ts">
  // Part to download: Full video / Selected part, Start and End fields.
  import { formatDuration } from "../format";
  import { t } from "../i18n";
  import SegmentedControl from "../components/SegmentedControl.svelte";
  import OptionRow from "./OptionRow.svelte";

  let { mode = $bindable(), start = $bindable(), end = $bindable(), range }:
    { mode: string; start: string; end: string; range: [number | null, number | null, string | null] } = $props();
</script>

<OptionRow title={t("Letöltendő rész")}>
  {#snippet aside()}
    <SegmentedControl inline width="230px" value={mode} onchange={(v) => (mode = v)}
      options={[["full", t("Teljes videó")], ["part", t("Kijelölt rész")]]} />
  {/snippet}
  {#if mode === "part"}
    <div class="clip">
      <span class="muted">{t("Kezdete")}</span>
      <div class="field sm time"><input bind:value={start} /></div>
      <span class="muted">{t("Vége")}</span>
      <div class="field sm time"><input bind:value={end} /></div>
      {#if range[2]}<span class="err">{range[2]}</span>
      {:else if range[0] !== null && range[1] !== null}
        <span class="muted">{t("{x} hosszú rész", { x: formatDuration(range[1] - range[0]) })}</span>{/if}
    </div>
  {/if}
</OptionRow>

<style>
  .clip { display: flex; align-items: center; gap: 8px; margin-top: 10px; flex-wrap: wrap; }
  .time { width: 96px; margin: 0 8px 0 0; }
  .time input { text-align: center; }
</style>
