<script lang="ts">
  // The card of a running (or failed) merge in the IN PROGRESS part of the Library.
  import { convertFileSrc } from "@tauri-apps/api/core";
  import { history } from "../history.svelte";
  import { cancelMerge, removeMerge, retryMerge, type MergeJob } from "../merges.svelte";
  import { t } from "../i18n";
  import ProgressBar from "./ProgressBar.svelte";

  let { job }: { job: MergeJob } = $props();
  const src = $derived(job.thumb && history.thumbDir ? convertFileSrc(`${history.thumbDir}/${job.thumb}`) : "");
  const count = $derived(job.spec.paths.length);
  let broken = $state(false);
</script>

<div class="card" class:error={job.state === "error"}>
  <div class="thumb">{#if src && !broken}<img {src} alt="" onerror={() => (broken = true)} />{/if}</div>
  <div class="body">
    <div class="top">
      <div class="name">{job.title}</div>
      <div class="btns">
        {#if job.state === "active"}
          <button class="btn secondary sm" disabled={!job.canCancel} onclick={() => cancelMerge(job)}>{t("Megszakítás")}</button>
        {:else if job.state === "error"}
          <button class="btn secondary sm" onclick={() => retryMerge(job)}>{t("Újrapróbálás")}</button>
          <button class="btn secondary sm" onclick={() => removeMerge(job)}>{t("Eltávolítás")}</button>
        {/if}
      </div>
    </div>
    <div class="sub">{t("Összefűzés · {n} videó", { n: count })}</div>
    <ProgressBar value={job.state === "error" ? 100 : job.pct} tone={job.state === "error" ? "error" : ""} />
    <div class="status" class:err={job.state === "error"}>{job.text}</div>
    {#if job.reason && job.state === "active"}<div class="reason">{job.reason}</div>{/if}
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
  .sub { color: var(--GREY); font-size: 11px; margin: 2px 0 8px; }
  .status { font-size: 12px; color: var(--GREY); margin-top: 6px; white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
  .reason { font-size: 11px; color: var(--GREY); margin-top: 2px; overflow-wrap: anywhere; }
  .status.err { color: var(--TEXT); }
</style>
