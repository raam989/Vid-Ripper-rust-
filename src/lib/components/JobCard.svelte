<script lang="ts">
  // The card of a download in the IN PROGRESS part of the Library.
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { cancelJob, deleteJob, dismissJob, jobName, retryJob, stopLive, type Job } from "../downloads.svelte";
  import { t } from "../i18n";
  import ProgressBar from "./ProgressBar.svelte";

  let { job }: { job: Job } = $props();
  const name = $derived.by(() => {
    const n = job.title || jobName(job);
    return n.length <= 120 ? n : n.slice(0, 119) + "…";
  });
  const shownUrl = $derived(job.sourceUrl || job.url);
  const link = $derived(shownUrl.length <= 58 ? shownUrl : shownUrl.slice(0, 57) + "…");
  let broken = $state(false);
  // while recording live: a red, moving striped bar and the "Stop and save" button
  const recording = $derived(job.live && job.state === "active" && job.canCancel && !job.liveStopping);

  // The percentage does not jump but quickly counts up to the new value (e.g. 41, 43, 45%), as in
  // the Python version: every 30 ms it grows by 35% of the remaining difference.
  let shownPct: number | null = null; // the shown value (no need to track it: the text is tracked)
  let shownText = $state("");
  $effect(() => {
    const text = job.text;
    const m = /^(\d+)%([\s\S]*)$/.exec(text);
    if (!m || job.state !== "active") {
      shownPct = null;
      shownText = text;
      return;
    }
    const target = Number(m[1]), rest = m[2];
    let shown = shownPct === null || target < shownPct ? target : shownPct;
    const step = () => {
      if (shown < target) shown += Math.max(1, Math.round((target - shown) * 0.35));
      shownPct = shown;
      shownText = `${shown}%${rest}`;
    };
    step();
    const timer = setInterval(() => {
      if (shown >= target) return clearInterval(timer);
      step();
    }, 30);
    return () => clearInterval(timer);
  });
</script>

<div class="card" class:error={job.state === "error"}>
  <div class="thumb">{#if job.thumbnail && !broken}<img src={job.thumbnail} alt="" onerror={() => (broken = true)} />{/if}</div>
  <div class="body">
    <div class="top">
      <div class="name">{name}</div>
      <div class="btns">
        {#if job.state === "active" && job.live}
          <button class="btn primary sm" disabled={!recording} onclick={() => stopLive(job)}>{t("■  Leállítás és mentés")}</button>
        {/if}
        {#if job.state === "waiting" || job.state === "active"}
          <button class="btn secondary sm" disabled={!job.canCancel} onclick={() => cancelJob(job)}>{t("Megszakítás")}</button>
        {:else if job.state === "error"}
          {#if job.retryOk}<button class="btn secondary sm" onclick={() => retryJob(job)}>{t("Újrapróbálás")}</button>{/if}
          <button class="btn secondary sm danger-text" onclick={() => deleteJob(job)}>{t("Törlés")}</button>
        {:else if job.state === "done"}
          <button class="btn secondary sm" onclick={() => dismissJob(job)}>{t("Eltávolítás")}</button>
        {/if}
      </div>
    </div>
    <button class="link" onclick={() => openUrl(shownUrl)}>{link}</button>
    <ProgressBar value={job.state === "error" || (job.live && job.state === "done") ? 100 : job.pct}
      tone={job.state === "error" ? "error" : ""} live={recording && job.liveSecs >= 0} />
    <div class="status" class:err={job.state === "error"}>{shownText}</div>
  </div>
</div>

<style>
  .card {
    display: flex; gap: 14px; background: var(--PANEL); border: 1px solid var(--BORDER);
    border-radius: calc(var(--radius) + 4px); padding: 12px; margin-bottom: 8px;
  }
  .card.error { border-color: var(--DANGER); }
  .thumb { width: 112px; height: 63px; flex: none; border-radius: var(--radius); overflow: hidden; background: var(--CHIP); }
  img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .body { flex: 1; min-width: 0; }
  .top { display: flex; gap: 10px; align-items: flex-start; }
  .name { flex: 1; min-width: 0; font-size: 13px; font-weight: 700; overflow-wrap: anywhere; }
  .btns { display: flex; gap: 6px; flex: none; }
  .link {
    display: block; background: none; border: 0; padding: 0; margin: 2px 0 8px; color: var(--ACCENT_TEXT);
    font: 11px var(--font); text-decoration: underline; cursor: pointer; text-align: left;
  }
  .status { font-size: 12px; color: var(--GREY); margin-top: 6px; white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
  .status.err { color: var(--TEXT); }
</style>
