<script lang="ts">
  // Library (formerly History). At the top the running downloads (IN PROGRESS), below the cards of
  // the finished videos.
  import { tick } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { SvelteSet } from "svelte/reactivity";
  import { app } from "../app.svelte";
  import { confirm } from "../dialogs.svelte";
  import { activeCount, applySpeedLimit, clearDoneJobs, downloads, waitingCount } from "../downloads.svelte";
  import { updateSettings } from "../app.svelte";
  import { fmtMb } from "../format";
  import {
    addLocalFiles, cancelScan, checkMissing, groupOf, HIST_PAGE, history, historyLabel, historyView, missingCount, scanMissing, setEntries,
    type Entry, type Kind, type Sort,
  } from "../history.svelte";
  import { t } from "../i18n";
  import EmptyState from "../components/EmptyState.svelte";
  import HistoryCard from "../components/HistoryCard.svelte";
  import JobCard from "../components/JobCard.svelte";
  import MergeCard from "../components/MergeCard.svelte";
  import MergeDialog from "../components/MergeDialog.svelte";
  import { merges, openMergeDialog } from "../merges.svelte";
  import { showToast } from "../toasts.svelte";
  import LockOverlay from "../components/LockOverlay.svelte";
  import PopupMenu from "../components/PopupMenu.svelte";
  import { lock } from "../lock.svelte";

  // the view is not saved: at startup date + all
  let sort: Sort = $state("date");
  let kind: Kind = $state("all");
  let viewOpen = $state(false);
  let searchOpen = $state(false);
  let searchText = $state("");
  let query = $state(""); // follows the field with a 200 ms delay
  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let shown = $state(HIST_PAGE);
  let searchInput: HTMLInputElement | undefined = $state();

  // selection mode: remembers the ids of the entries (not their position)
  let selMode = $state(false);
  const sel = new SvelteSet<string>();
  let anchor: string | null = null;

  const entries = $derived(history.entries);
  const view = $derived(historyView(entries, query, sort, kind));
  const page = $derived(view.slice(0, shown));
  const rest = $derived(view.length - page.length);

  // when switching to the page, missing files are checked in the background (a file may have been
  // deleted meanwhile, or the NAS came back)
  $effect(() => {
    if (app.page === "hist" && !lock.locked) checkMissing();
  });

  // if an entry must be shown (clicking a notification) and the filter hides it
  $effect(() => {
    const id = history.openId;
    if (!id) return;
    if (!view.some((e) => e.id === id)) {
      searchText = query = "";
      searchOpen = false;
      kind = "all";
    }
    const pos = view.findIndex((e) => e.id === id);
    if (pos >= shown) shown = (Math.floor(pos / HIST_PAGE) + 1) * HIST_PAGE;
  });

  function onSearchInput() {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(() => {
      query = searchText;
      shown = HIST_PAGE;
    }, 200);
  }

  async function toggleSearch() {
    if (searchOpen) {
      searchOpen = false;
      searchText = query = ""; // the filter is cleared, the full list comes back
      return;
    }
    searchOpen = true;
    await tick();
    searchInput?.focus();
  }

  const subtitle = $derived.by(() => {
    const a = activeCount(), w = waitingCount();
    const parts: string[] = [];
    if (a || w) parts.push(w ? t("{a} letöltés fut, {w} vár", { a, w }) : t("{a} letöltés fut", { a }));
    if (query.trim() || kind !== "all") {
      parts.push(t("{n__hist_view} találat ({n_history} bejegyzésből)", { n__hist_view: view.length, n_history: entries.length }));
    } else if (app.settings.history_limit === 0) {
      parts.push(t("Az előzmények ki vannak kapcsolva"));
    } else if (entries.length) {
      parts.push(t("{n} videó letöltve", { n: entries.length }));
    }
    return parts.join(" · ") || t("Az elkészült letöltéseid itt jelennek meg.");
  });

  const parallelText = $derived(
    Number(app.settings.max_parallel) === 0
      ? t("Minden letöltés egyszerre fut, nincs várakozó sor.")
      : t("Egyszerre legfeljebb {max_parallel} letöltés fut, a többi sorban vár.", { max_parallel: app.settings.max_parallel }),
  );
  const hasDone = $derived(downloads.jobs.some((j) => j.state === "done"));

  // speed limit quick switch: on/off with one click
  const speedLabel = $derived(
    app.settings.speed_limit_on ? t("Sebességkorlát: {x} MB/s", { x: fmtMb(Number(app.settings.speed_limit)) }) : t("Sebességkorlát: ki"),
  );
  async function toggleSpeed() {
    await updateSettings({ speed_limit_on: !app.settings.speed_limit_on });
    applySpeedLimit(true);
  }

  // ---------- cards ----------
  function toggleCard(e: Entry) {
    if (history.openId === e.id) collapse(e.id);
    else {
      if (history.openId) collapse(history.openId);
      history.openId = e.id;
    }
  }

  function collapse(id: string) {
    history.openId = null;
    history.fresh.delete(id); // watched: the "New" mark disappears
  }

  function selectCard(e: Entry, ev: MouseEvent) {
    const anchorPos = view.findIndex((x) => x.id === anchor);
    const pos = view.findIndex((x) => x.id === e.id);
    if (ev.shiftKey && anchorPos >= 0 && pos >= 0) {
      const [a, b] = [Math.min(anchorPos, pos), Math.max(anchorPos, pos)];
      for (const x of view.slice(a, b + 1)) sel.add(x.id);
    } else if (sel.has(e.id)) sel.delete(e.id);
    else sel.add(e.id);
    anchor = e.id;
  }

  function toggleSelectMode() {
    selMode = !selMode;
    sel.clear();
    anchor = null;
    if (selMode && history.openId) collapse(history.openId);
  }

  // ---------- merge ----------
  /** The selected videos into the merge dialog, in the Library's current order. */
  function mergeSelected() {
    const items = view.filter((e) => sel.has(e.id)).map((e) => ({ path: e.path, title: e.title || e.name, thumb: e.thumb }));
    openMergeDialog(items);
  }

  function closeMerge(started: boolean) {
    merges.dialog = null;
    if (started && selMode) toggleSelectMode();
  }

  // Cmd+K "Merge videos…": with a selection the dialog opens right away; without one, selection
  // mode
  $effect(() => {
    if (!merges.request) return;
    merges.request = false;
    if (selMode && sel.size) mergeSelected();
    else {
      if (!selMode) toggleSelectMode();
      showToast({ title: t("Jelöld ki az összefűzendő videókat"), message: t("Utána nyomd meg az Összefűzés gombot.") });
    }
  });

  function selectAll() {
    if (!selMode) toggleSelectMode();
    for (const e of view) sel.add(e.id);
  }

  /** Delete from the history: the files stay on the disk. */
  async function deleteEntries(ids: string[]) {
    const list = entries.filter((e) => ids.includes(e.id));
    if (!list.length) return;
    let question: string;
    if (list.length === 1) {
      question = t("Biztosan törlöd ezt a bejegyzést az előzményekből?\n\n{x}\n\nA fájl a lemezen megmarad.", { x: historyLabel(list[0]) });
    } else {
      const names = list.slice(0, 5).map(historyLabel).join("\n");
      const more = list.length > 5 ? t("\n... és még {x}", { x: list.length - 5 }) : "";
      question = t("Biztosan törlöd a kijelölt {n_indices} bejegyzést az előzményekből?\n\n{names}{more}\n\nA fájlok a lemezen megmaradnak.", { n_indices: list.length, names, more });
    }
    if (!(await confirm(t("Törlés az előzményből"), question, t("Törlés"), t("Mégse"), true))) return;
    history.openId = null;
    sel.clear();
    setEntries(await invoke<Entry[]>("history_remove", { ids: list.map((e) => e.id) }));
  }

  async function clearHistory() {
    if (!entries.length) return;
    const ok = await confirm(t("Összes előzmény törlése"),
      t("Biztosan törlöd az összes előzményt ({n_history} bejegyzés)?\n\nA letöltött fájlok a lemezen megmaradnak.", { n_history: entries.length }),
      t("Törlés"), t("Mégse"), true);
    if (ok) setEntries(await invoke<Entry[]>("history_remove", { ids: entries.map((e) => e.id) }));
  }

  // ---------- keys: Cmd/Ctrl+A, Delete/Backspace, Cmd/Ctrl+F ----------
  function onKey(e: KeyboardEvent) {
    if (app.page !== "hist" || lock.locked || document.querySelector("[role=dialog]")) return;
    const typing = (e.target as HTMLElement)?.closest("input, textarea, select");
    const mod = app.platform === "mac" ? e.metaKey : e.ctrlKey;
    if (mod && e.key.toLowerCase() === "f" && entries.length) {
      e.preventDefault();
      if (!searchOpen) toggleSearch();
      else searchInput?.focus();
    } else if (!typing && mod && e.key.toLowerCase() === "a" && entries.length) {
      e.preventDefault();
      selectAll();
    } else if (!typing && (e.key === "Delete" || e.key === "Backspace")) {
      const ids = selMode ? [...sel] : history.openId ? [history.openId] : [];
      if (ids.length) {
        e.preventDefault();
        deleteEntries(ids);
      }
    }
  }

  function pickView(value: string) {
    const [what, v] = value.split(":");
    if (what === "sort") sort = v as Sort;
    else {
      kind = v as Kind;
      shown = HIST_PAGE;
    }
  }

  const sorts: [Sort, string][] = [["date", t("Dátum (újabb elöl)")], ["name", t("Név (A-tól Z-ig)")], ["size", t("Méret (nagyobb elöl)")]];
  const kinds: [Kind, string][] = [["all", t("Minden")], ["video", t("Csak videó")], ["audio", t("Csak mp3 (hang)")]];
</script>

<svelte:window onkeydown={onKey} />

{#if lock.locked}
  <!-- when locked, the cover over the whole Library page hides it (the running downloads too) -->
  <LockOverlay />
{:else}
<h1>{t("Könyvtár")}</h1>
<p class="sub">{subtitle}</p>

{#if searchOpen}
  <div class="search">
    <div class="field"><input bind:this={searchInput} bind:value={searchText} oninput={onSearchInput}
      onkeydown={(e) => e.key === "Escape" && toggleSearch()} spellcheck="false" /></div>
    <button class="btn secondary sm" onclick={() => { searchText = query = ""; searchInput?.focus(); }}>{t("Szöveg törlése")}</button>
  </div>
  <p class="hint">{t("Feltöltő, cím, dátum vagy weboldal neve (több szó is lehet).")}</p>
{/if}

<div class="tools">
  {#if entries.length}
    <button class="btn secondary sm" onclick={toggleSearch}>{t("Keresés")}</button>
    <div class="menu-wrap">
      <button class="btn secondary sm" onclick={() => (viewOpen = !viewOpen)}>{t("Nézet")}</button>
      {#if viewOpen}
        <PopupMenu onclose={() => (viewOpen = false)} onpick={pickView} items={[
          { kind: "header", label: t("Rendezés") },
          ...sorts.map(([v, label]) => ({ kind: "item" as const, label, value: `sort:${v}`, checked: sort === v })),
          { kind: "sep" },
          { kind: "header", label: t("Szűrés típus szerint") },
          ...kinds.map(([v, label]) => ({ kind: "item" as const, label, value: `kind:${v}`, checked: kind === v })),
        ]} />
      {/if}
    </div>
    <button class="btn sm" class:primary={selMode} class:secondary={!selMode} onclick={toggleSelectMode}>{t("Kijelölés")}</button>
  {/if}
  {#if app.settings.history_limit !== 0}
    <button class="btn secondary sm" disabled={history.adding !== null} onclick={() => addLocalFiles()}>{t("Videó hozzáadása…")}</button>
  {/if}
  <!-- only if a file is missing: search a folder with its subfolders -->
  {#if missingCount() && history.scanDirs === null}
    <button class="btn secondary sm" onclick={scanMissing}>{t("Hiányzók keresése mappában… ({n})", { n: missingCount() })}</button>
  {/if}
  {#if hasDone}<button class="btn secondary sm" onclick={clearDoneJobs}>{t("Készek eltávolítása")}</button>{/if}
  <span class="grow"></span>
  <button class="btn sm" class:primary={app.settings.speed_limit_on} class:secondary={!app.settings.speed_limit_on} onclick={toggleSpeed}>{speedLabel}</button>
</div>

{#if history.adding !== null}
  <!-- adding videos from the computer: ffprobe and thumbnail for each file -->
  <div class="selbar">
    <span class="spin" aria-hidden="true"></span>
    <span class="sellabel">{t("Videók hozzáadása… ({done}/{total})", { done: history.adding[0], total: history.adding[1] })}</span>
  </div>
{/if}

{#if history.scanDirs !== null}
  <!-- progress of the folder search (can take long for a big folder or on a NAS) -->
  <div class="selbar">
    <span class="spin" aria-hidden="true"></span>
    <span class="sellabel">{t("Hiányzó videók keresése… ({n} mappa átnézve)", { n: history.scanDirs })}</span>
    <button class="btn secondary sm" onclick={cancelScan}>{t("Mégse")}</button>
  </div>
{/if}

{#if selMode}
  <div class="selbar">
    <span class="sellabel">{sel.size ? t("{n} videó kijelölve", { n: sel.size }) : t("Kattints a kártyákra a kijelöléshez")}</span>
    <button class="btn secondary sm" onclick={selectAll}>{t("Mind kijelölése")}</button>
    <button class="btn sm primary" disabled={!sel.size} onclick={mergeSelected}>
      {sel.size ? t("Összefűzés… ({n})", { n: sel.size }) : t("Összefűzés…")}</button>
    <button class="btn sm danger" disabled={!sel.size} onclick={() => deleteEntries([...sel])}>
      {sel.size ? t("Törlés ({n})", { n: sel.size }) : t("Törlés")}</button>
    <button class="btn secondary sm" onclick={toggleSelectMode}>{t("Kész")}</button>
  </div>
{/if}

{#if downloads.jobs.length || merges.jobs.length}
  <div class="jobs" class:dim={selMode}>
    <div class="section"><span class="group-title">{t("FOLYAMATBAN")}</span>
      {#if downloads.jobs.length}<span class="par">{parallelText}</span>{/if}</div>
    <!-- merges on top, downloads below them; the newest goes to the top -->
    {#each [...merges.jobs].reverse() as job (job.id)}<MergeCard {job} />{/each}
    {#each [...downloads.jobs].reverse() as job (job.id)}<JobCard {job} />{/each}
  </div>
{/if}

{#each page as entry, i (entry.id)}
  <!-- the first group title: "DOWNLOADED · TODAY"; when not sorting by date only "DOWNLOADED" -->
  {#if sort === "date" && (i === 0 || groupOf(page[i - 1]) !== groupOf(entry))}
    <div class="group-title">{i === 0 ? t("LETÖLTVE · {x}", { x: groupOf(entry) }) : groupOf(entry)}</div>
  {:else if i === 0}
    <div class="group-title">{t("LETÖLTVE")}</div>
  {/if}
  <HistoryCard {entry} open={history.openId === entry.id} {selMode} selected={sel.has(entry.id)}
    missing={history.missing.has(entry.path)} fresh={history.fresh.has(entry.id)}
    onselect={(ev) => selectCard(entry, ev)} ontoggle={() => toggleCard(entry)}
    ondelete={() => deleteEntries([entry.id])} />
{/each}

<div class="foot">
  {#if rest > 0}
    <button class="btn secondary sm more" onclick={() => (shown += HIST_PAGE)}>{t("Továbbiak ({n} még)", { n: rest })}</button>
  {/if}
  {#if entries.length && !view.length}
    <EmptyState kind="search" title={t("Nincs találat")}
      hint={kind !== "all" ? t("Próbálj másik kifejezést vagy szűrést.") : t("Próbálj másik kifejezést.")} />
  {:else if !entries.length && !downloads.jobs.length && !merges.jobs.length}
    {#if app.settings.history_limit === 0}
      <EmptyState kind="clock" title={t("Az előzmények ki vannak kapcsolva")} hint={t("A Beállításokban bekapcsolhatod.")} />
    {:else}
      <EmptyState kind="clock" title={t("Még nincs letöltés")} hint={t("Az elkészült letöltéseid itt jelennek meg.")} />
    {/if}
  {/if}
  {#if entries.length}
    <div class="clear"><button class="btn secondary sm danger-text" onclick={clearHistory}>{t("Összes előzmény törlése")}</button></div>
  {/if}
</div>
{/if}

{#if merges.dialog && !lock.locked}
  <MergeDialog items={merges.dialog} onclose={closeMerge} />
{/if}

<style>
  .sub { margin-bottom: 14px; }
  .search { display: flex; gap: 8px; align-items: center; }
  .search .field { flex: 1; margin: 0; height: 38px; }
  .hint { color: var(--GREY); font-size: 12px; margin: 6px 0 14px; }
  .tools { display: flex; gap: 8px; margin-bottom: 12px; flex-wrap: wrap; }
  .grow { flex: 1; }
  .menu-wrap { position: relative; }
  .selbar {
    display: flex; align-items: center; gap: 6px; background: var(--PANEL); border: 1px solid var(--ACCENT);
    border-radius: calc(var(--radius) + 4px); padding: 8px 14px; margin-bottom: 8px;
  }
  .spin {
    width: 13px; height: 13px; border-radius: 50%; flex: none; margin-right: 4px; color: var(--ACCENT);
    border: 2px solid currentColor; border-right-color: transparent; animation: spin 0.8s linear infinite;
  }
  @keyframes spin { to { transform: rotate(360deg); } }
  .sellabel { flex: 1; font-size: 13px; font-weight: 700; }
  .jobs { margin-bottom: 10px; }
  .jobs.dim { opacity: 0.5; }
  .section { display: flex; justify-content: space-between; gap: 12px; margin: 4px 4px 6px; align-items: baseline; }
  .section .group-title { margin: 0; }
  .par { color: var(--GREY); font-size: 11px; text-align: right; }
  .foot { display: flex; flex-direction: column; align-items: stretch; }
  .more { align-self: center; width: 220px; margin: 6px 0 4px; }
  .clear { display: flex; justify-content: flex-end; margin: 14px 0 4px; }
</style>
