<script lang="ts" module>
  /** the value of "Audio only (mp3)" and of "Best available" (unknown resolution) */
  export const AUDIO = "audio";
  export const BEST = "best";
</script>

<script lang="ts">
  // Resolution: at most 6 resolutions on the capsule, the rest in the "Other ▾" menu, "Audio only"
  // at the end; for an HDR resolution the "download in HDR quality" checkbox.
  import { t } from "../i18n";
  import PopupMenu from "../components/PopupMenu.svelte";
  import SegmentedControl from "../components/SegmentedControl.svelte";
  import OptionRow from "./OptionRow.svelte";

  const RES_SEG_MAX = 6; // this many resolutions fit on the capsule

  let { heights, hasVideo, resolution = $bindable(), hdr = $bindable(), hdrHere, ready }:
    { heights: number[]; hasVideo: boolean; resolution: string; hdr: boolean; hdrHere: boolean; ready: boolean } = $props();
  let moreOpen = $state(false);

  const values = $derived.by(() => {
    const v = heights.map(String);
    if (!heights.length && hasVideo) v.push(BEST); // the video is there, only its resolution is unknown
    return v;
  });
  const shown = $derived(values.slice(0, RES_SEG_MAX));
  const more = $derived(values.slice(RES_SEG_MAX));
  const label = (v: string) => (v === BEST ? t("Legjobb elérhető") : `${v}p`);
  const options = $derived.by(() => {
    const opts: [string, string][] = shown.map((v) => [v, label(v)]);
    if (more.length) opts.push(["__more", more.includes(resolution) ? `${resolution}p ▾` : t("Más ▾")]);
    opts.push([AUDIO, t("Csak hang")]);
    return opts;
  });

  function pick(v: string) {
    if (v === "__more") moreOpen = !moreOpen;
    else resolution = v;
  }
</script>

<OptionRow title={t("Felbontás")}>
  {#snippet aside()}
    {#if hdrHere}<label class="check"><input type="checkbox" bind:checked={hdr} />{t("letöltés HDR minőségben")}</label>{/if}
  {/snippet}
  {#if ready}
    <div class="res">
      <SegmentedControl {options} value={more.includes(resolution) ? "__more" : resolution} onchange={pick} />
      {#if moreOpen}
        <PopupMenu align="right" top={46} onclose={() => (moreOpen = false)} onpick={pick}
          items={more.map((v) => ({ kind: "item" as const, label: `${v}p`, value: v }))} />
      {/if}
    </div>
  {:else}
    <span class="row-note">{t("Előbb kérd le a videó adatait.")}</span>
  {/if}
</OptionRow>

<style>
  .res { position: relative; }
</style>
