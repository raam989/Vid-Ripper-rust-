<script lang="ts">
  // Custom value row: small field, unit, error text; it applies on Enter or on leaving the field.
  // Used for parallel downloads and the speed limit.
  import { onMount } from "svelte";
  import { t } from "../i18n";
  let { value = $bindable(), unit, error = "", onapply }: { value: string; unit: string; error?: string; onapply: () => void } = $props();
  let input: HTMLInputElement | undefined = $state();
  onMount(() => {
    input?.focus();
    input?.select();
  });
</script>

<div class="custom">
  <span class="muted">{t("Egyéni érték:")}</span>
  <div class="field sm"><input bind:this={input} bind:value onblur={onapply} onkeydown={(e) => e.key === "Enter" && onapply()} /></div>
  <span class="muted">{unit}</span>
  {#if error}<span class="err">{error}</span>{/if}
</div>

<style>
  .custom { display: flex; align-items: center; gap: 8px; margin-top: 8px; }
  .field { margin: 0; width: 90px; }
  input { text-align: center; }
</style>
