<script lang="ts">
  // Password dialog with one or more fields. `validate` gives an error text for the entered values
  // (or null if they are fine); only then does it close.
  import { t } from "../i18n";
  import Dialog from "./Dialog.svelte";
  let { heading, message = "", labels, okText, danger = false, validate, onresult }: {
    heading: string; message?: string; labels: string[]; okText: string; danger?: boolean;
    validate: (values: string[]) => Promise<string | null>; onresult: (values: string[] | null) => void;
  } = $props();
  // svelte-ignore state_referenced_locally
  let values = $state(labels.map(() => ""));
  let error = $state("");
  let busy = $state(false);

  async function accept() {
    if (busy) return;
    busy = true;
    const err = await validate(values);
    busy = false;
    if (err) error = err;
    else onresult([...values]);
  }
</script>

<Dialog onclose={() => onresult(null)} width={380}>
  <h2>{heading}</h2>
  {#if message}<p class="msg">{message}</p>{/if}
  {#each labels as label, i (label)}
    <label class="lbl" for="pw{i}">{label}</label>
    <!-- svelte-ignore a11y_autofocus -->
    <div class="field"><input id="pw{i}" type="password" bind:value={values[i]} autofocus={i === 0}
      onkeydown={(e) => e.key === "Enter" && accept()} /></div>
  {/each}
  {#if error}<p class="err">{error}</p>{/if}
  <div class="actions">
    <button class="btn secondary" onclick={() => onresult(null)}>{t("Mégse")}</button>
    <button class="btn" class:primary={!danger} class:danger disabled={busy} onclick={accept}>{okText}</button>
  </div>
</Dialog>

<style>
  h2 { font-size: 14px; margin: 0 0 8px; }
  .msg { font-size: 12px; color: var(--GREY); margin: 0 0 10px; line-height: 1.4; }
  .lbl { display: block; font-size: 12px; color: var(--GREY); margin-top: 10px; }
  .field { margin-top: 4px; }
  .err { margin: 10px 0 0; }
  .actions { display: flex; justify-content: flex-end; gap: 10px; margin-top: 18px; }
  .actions .btn { min-width: 100px; }
</style>
