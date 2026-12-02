<script lang="ts">
  // Download folder: the dropdown has the last 5 folders that still exist (none when the history is
  // locked), with Browse… next to it.
  import { invoke } from "@tauri-apps/api/core";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { app, updateSettings } from "../app.svelte";
  import { lock } from "../lock.svelte";
  import { t } from "../i18n";
  import Select from "../components/Select.svelte";
  import OptionRow from "./OptionRow.svelte";

  const folder = $derived(app.settings.folder as string);
  let recent: string[] = $state([]);
  $effect(() => {
    const list = [...(app.settings.recent_folders ?? [])];
    invoke<string[]>("existing_dirs", { dirs: list }).then((r) => (recent = r));
  });
  const options = $derived(
    [folder, ...(lock.locked ? [] : recent)].filter((f, i, all) => f && all.indexOf(f) === i).map((f): [string, string] => [f, f]),
  );

  async function browse() {
    const picked = await openDialog({ directory: true, defaultPath: folder });
    if (typeof picked === "string" && picked) updateSettings({ folder: picked });
  }
</script>

<OptionRow title={t("Letöltési mappa")}>
  {#snippet aside()}
    <div class="folder">
      <Select value={folder} onchange={(v) => updateSettings({ folder: v })} {options} />
      <button class="btn secondary sm" onclick={browse}>{t("Tallózás…")}</button>
    </div>
  {/snippet}
</OptionRow>

<style>
  .folder { display: flex; gap: 8px; flex: 1; justify-content: flex-end; max-width: 480px; min-width: 0; }
  .folder :global(.field) { flex: 1; min-width: 0; margin: 0; height: 32px; }
</style>
