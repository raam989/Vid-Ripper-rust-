<script lang="ts">
  // The message or question dialog open now (dialogs.svelte.ts).
  import { closeChoice, closeDialog, currentDialog } from "../dialogs.svelte";
  import Dialog from "./Dialog.svelte";
  const d = $derived(currentDialog());
</script>

{#if d}
  {#key d}
  <Dialog onclose={() => closeDialog(false)}>
    <h2 class:error={d.tone === "error"}>{d.heading}</h2>
    <p>{d.message}</p>
    <div class="actions">
      {#if d.kind === "choice" && d.choices}
        <!-- the first button is the main one (on the right), the others before it -->
        {#each [...d.choices.keys()].reverse() as i (i)}
          <button class="btn" class:primary={i === 0} class:secondary={i !== 0} onclick={() => closeChoice(i)}>{d.choices[i]}</button>
        {/each}
      {:else}
        {#if d.kind === "confirm"}<button class="btn secondary" onclick={() => closeDialog(false)}>{d.no}</button>{/if}
        <button class="btn" class:primary={!d.danger} class:danger={d.danger} onclick={() => closeDialog(true)}>{d.yes}</button>
      {/if}
    </div>
  </Dialog>
  {/key}
{/if}

<style>
  h2 { font-size: 14px; margin: 0 0 10px; }
  h2.error { color: var(--DANGER); }
  p { font-size: 13px; margin: 0 0 18px; line-height: 1.4; white-space: pre-wrap; max-width: 420px; user-select: text; overflow-wrap: anywhere; }
  .actions { display: flex; justify-content: flex-end; gap: 10px; }
  .actions .btn { min-width: 100px; }
</style>
