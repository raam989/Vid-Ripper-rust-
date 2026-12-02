<script lang="ts" module>
  export interface PlEntry { url: string; title: string; uploader: string; duration: number | null }
  export interface PlResult { chosen: PlEntry[]; res: string; sub: string; sponsorblock: boolean }
</script>

<script lang="ts">
  // Playlist, channel or several pasted links: here you can tick which videos to download, with a
  // shared quality and subtitle.
  import { formatDuration } from "../format";
  import { t } from "../i18n";
  import Dialog from "./Dialog.svelte";
  import Select from "./Select.svelte";

  let { title, entries, capped = false, defaultRes = "1080", sbLabel = null, onresult }:
    { title: string; entries: PlEntry[]; capped?: boolean; defaultRes?: string; sbLabel?: string | null; onresult: (r: PlResult | null) => void } = $props();
  let sb = $state(false);

  // every video is ticked by default; the dialog takes the initial values (it does not follow them)
  // svelte-ignore state_referenced_locally
  let picked = $state(entries.map(() => true));
  // svelte-ignore state_referenced_locally
  let res = $state(defaultRes);
  let sub = $state("none");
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
    if (chosen.length) onresult({ chosen, res, sub, sponsorblock: sb });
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
  .actions { display: flex; align-items: center; gap: 10px; margin-top: 16px; }
  .count { flex: 1; color: var(--GREY); font-size: 12px; }
  .actions .btn { min-width: 90px; }
</style>
