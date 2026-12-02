<script lang="ts">
  // What's new: the changes between versions, newest first.
  import { app } from "../app.svelte";
  import { CHANGELOG } from "../changelog";
  import { t } from "../i18n";
  import Dialog from "./Dialog.svelte";
  let { onclose }: { onclose: () => void } = $props();
</script>

<Dialog {onclose} width={560}>
  <div class="head"><h2>{t("Újdonságok")}</h2><button class="close-x" onclick={onclose} aria-label="close">✕</button></div>
  <p class="sub">{t("Jelenlegi verzió: v.{app_version}", { app_version: app.version })}</p>
  <div class="box">
    {#each CHANGELOG as rel (rel.version)}
      <div class="v">
        {rel.version === "0.x" ? t("Korábbi, 1.0 előtti verziók") : `v.${rel.version}`}
        {#if rel.version === app.version}<span class="new">{t("   jelenlegi")}</span>{/if}
      </div>
      <ul>{#each rel.items as item}<li>{t(item)}</li>{/each}</ul>
    {/each}
  </div>
</Dialog>

<style>
  h2 { font-size: 18px; margin: 0; }
  .sub { color: var(--GREY); font-size: 12px; margin: 2px 0 12px; }
  .box {
    background: var(--PANEL); border: 1px solid var(--BORDER); padding: 0 16px 14px; overflow-y: auto;
    min-height: 120px; max-height: 440px; font-size: 13px; user-select: text;
  }
  .v { font-size: 15px; font-weight: 700; margin: 14px 0 4px; }
  .new { font-size: 12px; color: var(--ACCENT_TEXT); white-space: pre; }
  ul { margin: 0; padding-left: 20px; }
  li { margin-bottom: 3px; }
  .head { display: flex; align-items: center; justify-content: space-between; }
</style>
