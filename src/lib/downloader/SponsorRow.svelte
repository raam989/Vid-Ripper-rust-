<script lang="ts">
  // SponsorBlock: checkbox and summary (how many parts, how long, which categories).
  import { liveLen } from "../format";
  import { t } from "../i18n";
  import { sbCheckLabel, sponsorCatNames, sponsorSummary } from "../sponsor";
  import OptionRow from "./OptionRow.svelte";
  let { wanted = $bindable(), segments }: { wanted: boolean; segments: [string, number, number][] } = $props();
  const count = $derived(sponsorSummary(segments));
</script>

<OptionRow title={t("SponsorBlock")}>
  {#snippet aside()}<label class="check"><input type="checkbox" bind:checked={wanted} />{sbCheckLabel()}</label>{/snippet}
  <span class="row-note">{t("{n} rész, összesen {total}: {cats}", { n: count[0], total: liveLen(count[1]), cats: sponsorCatNames(segments) })}</span>
</OptionRow>
