<script lang="ts">
  // Off / On switch for a boolean setting.
  import { t } from "../i18n";
  import SegmentedControl from "../components/SegmentedControl.svelte";
  let { value, onchange }: { value: boolean; onchange: (on: boolean) => void } = $props();
</script>

<SegmentedControl inline width="130px" value={value ? "on" : "off"} onchange={(v) => onchange(v === "on")}
  options={[["off", t("Ki")], ["on", t("Be")]]} />
