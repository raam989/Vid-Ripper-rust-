<script lang="ts" module>
  export interface PlEntry { url: string; title: string; uploader: string; duration: number | null }
  /** merge while downloading: the merged file's name (empty: the first video's title + "
   *  (egyben)"), keeping the separate videos, and the fade (0: none) */
  export interface PlMerge { name: string; keep: boolean; fade: number }
  export interface PlResult { chosen: PlEntry[]; res: string; sub: string; sponsorblock: boolean; merge: PlMerge | null }
</script>

<script lang="ts">
  // Playlist, channel or several pasted links: tick here which videos to download, with a common
  // quality and subtitles.
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { app, updateSettings } from "../app.svelte";
  import { formatDuration } from "../format";
  import { t } from "../i18n";
  import Dialog from "./Dialog.svelte";
  import Select from "./Select.svelte";

  let { title, entries, capped = false, defaultRes = "1080", sbLabel = null, mergeName = "", onresult }:
    { title: string; entries: PlEntry[]; capped?: boolean; defaultRes?: string; sbLabel?: string | null; mergeName?: string; onresult: (r: PlResult | null) => void } = $props();
  let sb = $state(false);

  // every video is ticked by default; the dialog takes the initial values (it does not follow them)
  // svelte-ignore state_referenced_locally
  let picked = $state(entries.map(() => true));
  // svelte-ignore state_referenced_locally
  let res = $state(defaultRes);
  let sub = $state("none");
  // merge into one video (only with at least two ticked videos); keeping the parts and the
  // transition are the last choice (setting), the switch itself always starts off
  let merge = $state(false);
  // svelte-ignore state_referenced_locally
  let outName = $state(mergeName);
  const folder = $derived(app.settings.folder as string);
  async function browse() {
    const picked = await openDialog({ directory: true, defaultPath: folder });
    if (typeof picked === "string" && picked) updateSettings({ folder: picked });
  }
  const keepParts = $derived(app.settings.merge_keep_parts === true);
  const fadeOn = $derived(app.settings.merge_transition === "fade");
  const count = $derived(picked.filter(Boolean).length);
  const head = $derived(title.length <= 46 ? title : title.slice(0, 45) + "…");

  const RES: [string, string][] = [["1080", "1080p"], ["720", "720p"], ["480", "480p"], ["360", "360p"], ["audio", t("Csak audio (mp3)")]];
  const SUBS: [string, string][] = [["none", t("Nincs")], ["orig", t("Eredeti nyelv")], ["hu", t("Magyar")], ["en", t("Angol")]];

  function name(e: PlEntry) {
    const n = e.title || t("Névtelen videó");
    const short = n.length <= 52 ? n : n.slice(0, 51) + "…";
    return e.duration ? `${short}  (${formatDuration(e.duration)})` : short;
  }

  function accept() {
    const chosen = entries.filter((_, i) => picked[i]);
    const m = merge && chosen.length >= 2
      ? { name: outName.trim(), keep: keepParts, fade: fadeOn ? Number(app.settings.merge_fade_seconds ?? 1) : 0 } : null;
    if (chosen.length) onresult({ chosen, res, sub, sponsorblock: sb, merge: m });
  }
</script>

<Dialog onclose={() => onresult(null)} width={540}>
  <h2>{head}</h2>
  <p class="note">
    {t("{n_entries} videót találtam", { n_entries: entries.length })}{capped ? t(" (az első {playlist_max}-ra korlátoztam)", { playlist_max: 100 }) : ""}{t(". Pipáld ki, amit le szeretnél tölteni.")}
  </p>
  <div class="list">
    {#each entries as e, i (e.url)}
      <label class="item"><input type="checkbox" bind:checked={picked[i]} /><span>{name(e)}</span></label>
    {/each}
  </div>
  <div class="tools">
    <button class="btn secondary sm" onclick={() => (picked = entries.map(() => true))}>{t("Mind")}</button>
    <button class="btn secondary sm" onclick={() => (picked = entries.map(() => false))}>{t("Egyik sem")}</button>
    <span class="grow"></span>
    <span class="lbl">{t("Minőség")}</span>
    <Select width="170px" value={res} onchange={(v) => (res = v)} options={RES} />
  </div>
  <div class="tools">
    <!-- SponsorBlock: only if the list has a YouTube video -->
    {#if sbLabel}<label class="check"><input type="checkbox" bind:checked={sb} />SponsorBlock: {sbLabel}</label>{/if}
    <span class="grow"></span>
    <span class="lbl">{t("Felirat (ha van)")}</span>
    <Select width="170px" value={sub} onchange={(v) => (sub = v)} options={SUBS} />
  </div>
  <div class="merge">
    <label class="check" class:off={count < 2}><input type="checkbox" bind:checked={merge} disabled={count < 2} />{t("Összefűzés egy videóba")}</label>
    {#if merge && count >= 2}
      <div class="grid">
        <span class="lbl">{t("Az összefűzött videó neve")}</span>
        <label class="field"><input bind:value={outName} spellcheck="false" placeholder={t("Az első videó címe (egyben)")} /></label>
        <span class="lbl">{t("Mappa")}</span>
        <div class="inline">
          <span class="path" title={folder}>{folder}</span>
          <button class="btn secondary sm" onclick={browse}>{t("Tallózás…")}</button>
        </div>
      </div>
      <div class="sub-opts">
        <label class="check"><input type="checkbox" checked={keepParts}
          onchange={(e) => updateSettings({ merge_keep_parts: (e.currentTarget as HTMLInputElement).checked })} />{t("Különálló videók megtartása")}</label>
        <label class="check"><input type="checkbox" checked={fadeOn}
          onchange={(e) => updateSettings({ merge_transition: (e.currentTarget as HTMLInputElement).checked ? "fade" : "none" })} />{t("Elsötétülés a videók között")}</label>
      </div>
      <p class="mnote">{t("A letöltések után az app egy fájlba fűzi a videókat, minden videó egy fejezet lesz a címével. Felirat nem kerül a kész fájlba.")}</p>
    {/if}
  </div>
  <div class="actions">
    <span class="count">{t("{n} kijelölve", { n: count })}</span>
    <button class="btn secondary" onclick={() => onresult(null)}>{t("Mégse")}</button>
    <button class="btn primary" disabled={!count} onclick={accept}>{t("Sorba állítás")}</button>
  </div>
</Dialog>

<style>
  h2 { font-size: 14px; margin: 0; }
  .note { color: var(--GREY); font-size: 12px; margin: 2px 0 10px; }
  .list {
    background: var(--PANEL); border: 1px solid var(--BORDER); border-radius: var(--radius);
    height: 300px; overflow-y: auto; padding: 4px 0;
  }
  .item { display: flex; align-items: center; gap: 8px; padding: 3px 10px; font-size: 13px; cursor: pointer; }
  .item:hover { background: color-mix(in srgb, var(--TEXT) 5%, var(--PANEL)); }
  .item input { accent-color: var(--ACCENT); margin: 0; flex: none; }
  .item span { overflow-wrap: anywhere; }
  .tools { display: flex; align-items: center; gap: 6px; margin-top: 10px; }
  .tools :global(.field) { margin: 0; height: 30px; }
  .grow { flex: 1; }
  .lbl { color: var(--GREY); font-size: 12px; margin-right: 2px; }
  .merge { margin-top: 12px; border-top: 1px solid var(--BORDER); padding-top: 10px; }
  .check { display: inline-flex; align-items: center; gap: 6px; font-size: 13px; cursor: pointer; }
  .check input { accent-color: var(--ACCENT); margin: 0; }
  .check.off { color: var(--GREY); cursor: default; }
  .grid { display: grid; grid-template-columns: auto 1fr; gap: 8px 12px; align-items: center; margin: 10px 0 0 22px; }
  .grid :global(.field) { margin: 0; height: 30px; }
  .inline { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .path { flex: 1; min-width: 0; font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sub-opts { display: flex; gap: 18px; margin: 8px 0 0 22px; }
  .mnote { color: var(--GREY); font-size: 11px; margin: 6px 0 0 22px; }
  .actions { display: flex; align-items: center; gap: 10px; margin-top: 16px; }
  .count { flex: 1; color: var(--GREY); font-size: 12px; }
  .actions .btn { min-width: 90px; }
</style>
