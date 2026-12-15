<script lang="ts">
  // The merge dialog: the order of the videos (drag or arrows), adding a video from the computer, a
  // common size for different videos, transition, the merged file's name and folder. The plan (fast
  // merge or re-encoding) is decided on the Rust side (merge_plan).
  import { invoke } from "@tauri-apps/api/core";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { app, updateSettings } from "../app.svelte";
  import { clock } from "../format";
  import { MEDIA_EXTS } from "../history.svelte";
  import { mergeErrorText, mergeReasonText, startMerge, type InputInfo, type MergeItem, type Plan } from "../merges.svelte";
  import { t } from "../i18n";
  import Dialog from "./Dialog.svelte";
  import SegmentedControl from "./SegmentedControl.svelte";
  import Select from "./Select.svelte";

  let { items, onclose }: { items: MergeItem[]; onclose: (started: boolean) => void } = $props();

  const folderOf = (p: string) => p.replace(/[\\/][^\\/]*$/, "");
  const stem = (p: string) => (p.split(/[\\/]/).pop() || p).replace(/\.[^.]+$/, "");

  // the dialog takes the initial list (then sorts its own copy)
  // svelte-ignore state_referenced_locally
  let list: MergeItem[] = $state(items.map((i) => ({ ...i })));
  /** path -> data (undefined: still loading, null: not video/audio or not found) */
  let infos: Record<string, InputInfo | null> = $state({});
  // the name follows the first video's title (also when reordering) until you edit it
  let name = $state("");
  let nameEdited = $state(false);
  $effect(() => {
    if (!nameEdited) name = list.length ? t("{x} (egyben)", { x: list[0].title }) : "";
  });
  // svelte-ignore state_referenced_locally
  let folder = $state(items.length ? folderOf(items[0].path) : String(app.settings.folder ?? ""));
  let plan = $state<Plan | null>(null);
  let busy = $state(false);

  const scaleSetting = $derived(String(app.settings.merge_scale_mode ?? "largest"));
  const transition = $derived(String(app.settings.merge_transition ?? "none"));
  const fadeSecs = $derived(Number(app.settings.merge_fade_seconds ?? 1));

  // data of the new (not yet known) files in the background
  $effect(() => {
    const unknown = list.map((i) => i.path).filter((p) => !(p in infos));
    if (!unknown.length) return;
    for (const p of unknown) infos[p] = undefined as unknown as null; // loading
    invoke<(InputInfo | null)[]>("merge_probe", { paths: unknown }).then((res) => {
      unknown.forEach((p, i) => (infos[p] = res[i]));
    });
  });

  const loading = $derived(list.some((i) => infos[i.path] === undefined));
  // with videos of the same size the Resolution row is hidden, so its setting does not count either
  // (otherwise a 720p chosen earlier would re-encode for nothing)
  const sameSize = $derived.by(() => {
    const v = list.map((i) => infos[i.path]).filter((x): x is InputInfo => !!x && x.has_video);
    return v.every((x) => x.width === v[0].width && x.height === v[0].height);
  });
  const scale = $derived(sameSize ? "largest" : scaleSetting);
  const bad = $derived(list.filter((i) => infos[i.path] === null));

  // the plan is recalculated on every change (calculation only, fast)
  $effect(() => {
    const ready = list.map((i) => infos[i.path]).filter((x): x is InputInfo => !!x);
    if (loading || bad.length || ready.length !== list.length) {
      plan = null;
      return;
    }
    invoke<Plan>("merge_plan", { inputs: ready, scale, fade: transition === "fade" }).then((p) => (plan = p));
  });

  const canStart = $derived(!!plan && !plan.error && !busy && name.trim() !== "" && folder !== "");

  function meta(i: MergeItem): string {
    const info = infos[i.path];
    if (info === undefined) return t("Adatok betöltése…");
    if (info === null) return t("Nem található, vagy nem videó/hang");
    const parts = [clock(info.duration)];
    if (info.has_video) parts.push(`${info.width}×${info.height}`);
    else parts.push(t("hang"));
    if (info.hdr) parts.push("HDR");
    return parts.join(" · ");
  }

  // ---------- order: drag and arrows ----------
  let dragFrom: number | null = $state(null);

  function dragStart(e: DragEvent, i: number) {
    dragFrom = i;
    // own data type: the window's link drop (+page onDrop) does not take it as a link
    e.dataTransfer?.setData("application/x-vr-merge", String(i));
    if (e.dataTransfer) e.dataTransfer.effectAllowed = "move";
  }

  function dragOver(e: DragEvent, i: number) {
    if (dragFrom === null) return;
    e.preventDefault();
    e.stopPropagation();
    if (i !== dragFrom) {
      move(dragFrom, i);
      dragFrom = i;
    }
  }

  function dragEnd(e?: DragEvent) {
    e?.preventDefault();
    e?.stopPropagation();
    dragFrom = null;
  }

  function move(from: number, to: number) {
    if (to < 0 || to >= list.length) return;
    const [x] = list.splice(from, 1);
    list.splice(to, 0, x);
  }

  function remove(i: number) {
    list.splice(i, 1);
  }

  async function addFromDisk() {
    const picked = await openDialog({ multiple: true, title: t("Videó hozzáadása az összefűzéshez"), filters: [{ name: t("Videó és hang"), extensions: MEDIA_EXTS }] });
    if (!picked) return;
    const paths = Array.isArray(picked) ? picked : [picked];
    for (const p of paths) list.push({ path: p, title: stem(p) });
    if (!folder && list.length) folder = folderOf(list[0].path);
  }

  async function browse() {
    const picked = await openDialog({ directory: true, defaultPath: folder || undefined });
    if (typeof picked === "string" && picked) folder = picked;
  }

  function setFade(v: string) {
    const n = Number(v.replace(",", "."));
    if (Number.isFinite(n) && n >= 0.2 && n <= 5) updateSettings({ merge_fade_seconds: Math.round(n * 10) / 10 });
  }

  function start() {
    if (!canStart || !plan) return;
    busy = true;
    startMerge({
      paths: list.map((i) => i.path), titles: list.map((i) => i.title), scale,
      fade: transition === "fade" && !plan.copy ? fadeSecs : 0, folder, name: name.trim(),
    }, list[0].thumb ?? null);
    onclose(true);
  }

  const SCALES: [string, string][] = [
    ["largest", t("Legnagyobb, fekete sávval")], ["first", t("Az első videó mérete")],
    ["2160", "2160p"], ["1440", "1440p"], ["1080", "1080p"], ["720", "720p"], ["480", "480p"],
  ];
  const TRANSITIONS: [string, string][] = [["none", t("Nincs")], ["fade", t("Elsötétülés")]];

  const info = $derived.by(() => {
    if (!list.length || list.length < 2) return { text: t("Legalább két videó kell az összefűzéshez."), error: true };
    if (bad.length) return { text: t("Egy vagy több fájl nem található, vagy nem videó/hang. Vedd ki a listából."), error: true };
    if (loading || !plan) return { text: t("Adatok betöltése…"), error: false };
    if (plan.error) return { text: mergeErrorText(plan.error), error: true };
    return {
      text: plan.copy ? t("Gyors összefűzés, minőségromlás nélkül.")
        : t("Újrakódolás szükséges, ez tovább tart: {x}.", { x: mergeReasonText(plan.reasons) }),
      error: false,
    };
  });
</script>

<Dialog onclose={() => onclose(false)} width={620}>
  <h2>{t("Videók összefűzése")}</h2>
  <p class="note">{t("A videók ebben a sorrendben kerülnek egy fájlba. A sorrendet húzással vagy a nyilakkal módosíthatod; minden videó egy fejezet lesz a címével.")}</p>

  <div class="list" role="list">
    {#each list as item, i (item.path + i)}
      <div class="row" role="listitem" class:dragging={dragFrom === i} class:bad={infos[item.path] === null}
        draggable="true" ondragstart={(e) => dragStart(e, i)} ondragover={(e) => dragOver(e, i)}
        ondrop={dragEnd} ondragend={() => dragEnd()}>
        <span class="grip" aria-hidden="true">⋮⋮</span>
        <span class="num">{i + 1}.</span>
        <div class="txt">
          <div class="title">{item.title}</div>
          <div class="meta">{meta(item)}</div>
        </div>
        <button class="icon" title={t("Feljebb")} disabled={i === 0} onclick={() => move(i, i - 1)}>↑</button>
        <button class="icon" title={t("Lejjebb")} disabled={i === list.length - 1} onclick={() => move(i, i + 1)}>↓</button>
        <button class="icon" title={t("Eltávolítás")} onclick={() => remove(i)}>✕</button>
      </div>
    {:else}
      <div class="empty">{t("Még nincs videó a listában. Jelöld ki őket a Könyvtárban, vagy add hozzá a gépről.")}</div>
    {/each}
  </div>
  <div class="tools">
    <button class="btn secondary sm" onclick={addFromDisk}>{t("+ Videó a gépről…")}</button>
    <span class="grow"></span>
    {#if plan && !plan.error}<span class="total">{t("Összesen: {x}", { x: clock(plan.duration) })}</span>{/if}
  </div>

  <div class="grid">
    {#if plan && !plan.error && !plan.same_size && !plan.audio_only}
      <span class="lbl">{t("Felbontás")}</span>
      <Select width="260px" value={scaleSetting} onchange={(v) => updateSettings({ merge_scale_mode: v })} options={SCALES} />
    {/if}
    <span class="lbl">{t("Átmenet")}</span>
    <div class="inline">
      <SegmentedControl inline width="220px" value={transition} onchange={(v) => updateSettings({ merge_transition: v })} options={TRANSITIONS} />
      {#if transition === "fade"}
        <label class="field secs"><input type="number" min="0.2" max="5" step="0.1" value={fadeSecs}
          onchange={(e) => setFade((e.currentTarget as HTMLInputElement).value)} /></label>
        <span class="unit">{t("mp")}</span>
      {/if}
    </div>
    <span class="lbl">{t("Fájlnév")}</span>
    <div class="inline">
      <label class="field grow"><input bind:value={name} spellcheck="false" oninput={() => (nameEdited = true)} /></label>
      {#if plan?.ext}<span class="unit">.{plan.ext}</span>{/if}
    </div>
    <span class="lbl">{t("Mappa")}</span>
    <div class="inline">
      <span class="path" title={folder}>{folder || t("nincs kiválasztva")}</span>
      <button class="btn secondary sm" onclick={browse}>{t("Tallózás…")}</button>
    </div>
  </div>

  <p class="info" class:error={info.error}>{info.text}</p>

  <div class="actions">
    <button class="btn secondary" onclick={() => onclose(false)}>{t("Mégse")}</button>
    <button class="btn primary" disabled={!canStart} onclick={start}>{t("Összefűzés")}</button>
  </div>
</Dialog>

<style>
  h2 { font-size: 14px; margin: 0; }
  .note { color: var(--GREY); font-size: 12px; margin: 2px 0 10px; }
  .list {
    background: var(--PANEL); border: 1px solid var(--BORDER); border-radius: var(--radius);
    height: 240px; overflow-y: auto; padding: 4px 0;
  }
  .row { display: flex; align-items: center; gap: 8px; padding: 5px 8px; font-size: 13px; cursor: grab; }
  .row:hover { background: color-mix(in srgb, var(--TEXT) 5%, var(--PANEL)); }
  .row.dragging { opacity: 0.5; }
  .row.bad .meta { color: var(--DANGER); }
  .grip { color: var(--GREY); font-size: 11px; letter-spacing: -2px; flex: none; }
  .num { color: var(--GREY); width: 22px; flex: none; text-align: right; }
  .txt { flex: 1; min-width: 0; }
  .title { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .meta { color: var(--GREY); font-size: 11px; }
  .icon {
    flex: none; width: 24px; height: 24px; border: 0; border-radius: var(--radius); background: none;
    color: var(--GREY); cursor: pointer; font-size: 13px;
  }
  .icon:hover:not(:disabled) { background: var(--CHIP); color: var(--TEXT); }
  .icon:disabled { opacity: 0.3; cursor: default; }
  .empty { color: var(--GREY); font-size: 12px; padding: 16px; text-align: center; }
  .tools { display: flex; align-items: center; gap: 6px; margin-top: 8px; }
  .grow { flex: 1; }
  .total { color: var(--GREY); font-size: 12px; }
  .grid { display: grid; grid-template-columns: auto 1fr; gap: 8px 12px; align-items: center; margin-top: 14px; }
  .grid :global(.field) { margin: 0; height: 30px; }
  .lbl { color: var(--GREY); font-size: 12px; }
  .inline { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .secs { width: 70px; }
  .unit { color: var(--GREY); font-size: 12px; }
  .path { flex: 1; min-width: 0; font-size: 12px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .info { font-size: 12px; color: var(--GREY); margin: 14px 0 0; white-space: pre-wrap; }
  .info.error { color: var(--DANGER); }
  .actions { display: flex; justify-content: flex-end; gap: 10px; margin-top: 16px; }
  .actions .btn { min-width: 110px; }
</style>
