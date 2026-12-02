<script lang="ts">
  // DOWNLOAD: parallel downloads, speed limit, temporary files, file name, metadata in the file,
  // browser cookies. SponsorBlock is a separate card.
  import { invoke } from "@tauri-apps/api/core";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { app, updateSettings } from "../app.svelte";
  import { message } from "../dialogs.svelte";
  import { applySpeedLimit, pump } from "../downloads.svelte";
  import { browserLabel, fmtMb, formatSize, pad, parseNumber } from "../format";
  import { t } from "../i18n";
  import Card from "../components/Card.svelte";
  import SegmentedControl from "../components/SegmentedControl.svelte";
  import Select from "../components/Select.svelte";
  import CustomValue from "./CustomValue.svelte";
  import OnOff from "./OnOff.svelte";
  import SponsorBlockCard from "./SponsorBlockCard.svelte";

  const s = $derived(app.settings);

  // ---------- parallel downloads ----------
  const PARALLEL_CUSTOM_MAX = 50;
  const parValue = $derived(s.parallel_custom ? "custom" : s.max_parallel === 0 ? "unlimited" : String(s.max_parallel));
  let parCustom = $state("");
  let parMsg = $state("");

  async function setParallel(value: string) {
    if (value === "custom") {
      parCustom = String(s.max_parallel || 3);
      parMsg = "";
      await updateSettings({ parallel_custom: true });
      return;
    }
    await updateSettings({ parallel_custom: false, max_parallel: value === "unlimited" ? 0 : Number(value) });
    pump(); // if more fit, the waiting ones start at once
  }

  async function applyParallelCustom() {
    const n = parseNumber(parCustom);
    const ok = n !== null && Number.isInteger(n) && n >= 1 && n <= PARALLEL_CUSTOM_MAX;
    parMsg = ok ? "" : t("1 és {b} közötti egész számot adj meg.", { b: PARALLEL_CUSTOM_MAX });
    if (ok && n !== s.max_parallel) {
      await updateSettings({ max_parallel: n });
      pump();
    }
  }

  // ---------- speed limit ----------
  const SPEED_LIMITS_MB = [1, 2, 5, 10, 20, 50];
  const SPEED_RANGE: [number, number] = [0.1, 1000];
  const speedChoice = $derived(s.speed_custom ? "custom" : String(s.speed_limit));
  let speedCustom = $state("");
  let speedMsg = $state("");

  async function setSpeedOn(on: boolean) {
    await updateSettings({ speed_limit_on: on });
    applySpeedLimit(true); // applies to running downloads at once too
  }

  async function setSpeedValue(mb: number | null, custom: boolean): Promise<boolean> {
    if (mb === null || mb < SPEED_RANGE[0] || mb > SPEED_RANGE[1]) return false;
    await updateSettings({ speed_limit: Number.isInteger(mb) ? mb : Math.round(mb * 100) / 100, speed_custom: custom });
    if (s.speed_limit_on) applySpeedLimit(true);
    return true;
  }

  async function onSpeedChoice(v: string) {
    if (v === "custom") {
      speedCustom = fmtMb(Number(s.speed_limit));
      speedMsg = "";
      await updateSettings({ speed_custom: true });
      return;
    }
    setSpeedValue(Number(v), false);
  }

  async function applySpeedCustom() {
    const ok = await setSpeedValue(parseNumber(speedCustom), true);
    speedMsg = ok ? "" : t("{a} és {b} MB/s közötti számot adj meg.", { a: fmtMb(SPEED_RANGE[0]), b: fmtMb(SPEED_RANGE[1]) });
  }

  // ---------- temporary files ----------
  let tempInfo = $state("");
  let tempDefault = $state("");
  async function refreshTemp(dir: string | null) {
    tempDefault = await invoke<string>("temp_dir_default");
    const shown = dir || t("Alapértelmezett (a rendszer ideiglenes mappája)");
    const free = await invoke<number | null>("disk_free", { path: dir || tempDefault });
    tempInfo = shown + (free !== null ? t("\nSzabad hely: {x}", { x: formatSize(free, true) })
      : t("\nA mappa most nem érhető el, addig az alapértelmezett lesz használva."));
  }
  $effect(() => {
    if (s.temp_local) refreshTemp(s.temp_dir ?? null);
  });

  async function chooseTemp() {
    const path = await openDialog({ directory: true, defaultPath: s.temp_dir || tempDefault, title: t("Ideiglenes fájlok mappája") });
    if (typeof path !== "string" || !path) return;
    if (!(await invoke<boolean>("dir_writable", { path }))) {
      message("error", t("Ebbe a mappába nem lehet írni."));
      return;
    }
    updateSettings({ temp_dir: path });
  }

  // ---------- file name ----------
  const NAME_STYLES: [string, string][] = [["date_title", t("Dátum_Cím (alap)")], ["title", t("Cím")], ["uploader_title", t("Feltöltő_Cím")], ["title_date", t("Cím_Dátum")]];
  const nameExample = $derived.by(() => {
    const d = new Date();
    const date = `${d.getFullYear()}_${pad(d.getMonth() + 1)}_${pad(d.getDate())}`;
    const title = t("Videó címe").trim().split(/\s+/).join("_");
    const who = t("Csatorna").trim().split(/\s+/).join("_");
    const bases: Record<string, string> = { title, uploader_title: `${who}_${title}`, title_date: `${title}_${date}` };
    return t("Például: {x}", { x: `${bases[s.name_style] ?? `${date}_${title}`}_1080p.mp4` });
  });

  // ---------- browser cookies ----------
  // the saved value is the internal name ("Nincs" or the browser). Only the browsers found on the
  // computer are listed (by their data folder, browsers.rs); the saved value stays in the list even
  // if the browser was removed since, so it is visible what is set
  let found: string[] = $state([]);
  invoke<string[]>("cookie_browsers").then((list) => (found = list)).catch(() => {});
  const BROWSERS = $derived([
    ...found, ...(s.cookie_browser && s.cookie_browser !== "Nincs" && !found.includes(s.cookie_browser) ? [s.cookie_browser] : []),
    "Nincs",
  ]);
</script>

<Card title={t("Egyszerre futó letöltések")} info={t("Ennyi letöltés fut egyszerre, a többi sorban vár, és akkor indul, amikor egy elkészül. Több egyszerre futó letöltés nem mindig gyorsabb, mert osztoznak az interneten. Korlátlannál minden letöltés azonnal indul.")}>
  <SegmentedControl value={parValue} onchange={setParallel}
    options={[["3", "3"], ["5", "5"], ["10", "10"], ["custom", t("Egyéni")], ["unlimited", t("Korlátlan")]]} />
  {#if s.parallel_custom}<CustomValue bind:value={parCustom} unit={t("letöltés")} error={parMsg} onapply={applyParallelCustom} />{/if}
</Card>

<Card title={t("Sebességkorlát")} info={t("Ha bekapcsolod, a letöltések együtt legfeljebb ennyi sebességgel töltenek, így a többi gép és alkalmazás is kényelmesen használhatja az internetet. Futó letöltésre is azonnal hat. Gyorsan ki- és bekapcsolhatod az Előzmények oldalon is.")}>
  {#snippet aside()}<OnOff value={s.speed_limit_on} onchange={setSpeedOn} />{/snippet}
  <Select value={speedChoice} onchange={onSpeedChoice}
    options={[...SPEED_LIMITS_MB.map((v): [string, string] => [String(v), `${fmtMb(v)} MB/s`]), ["custom", t("Egyéni…")]]} />
  {#if s.speed_custom}<CustomValue bind:value={speedCustom} unit="MB/s" error={speedMsg} onapply={applySpeedCustom} />{/if}
  <p class="card-note">{t("A futó letöltések az átállításkor egy pillanatra újraindulnak, és onnan folytatják, ahol tartottak.")}</p>
</Card>

<Card title={t("Ideiglenes fájlok helye")} info={t("Az alkalmazás letöltés közben ideiglenes fájlokkal dolgozik. Ez néha gondot jelenthet, ha közvetlenül NAS gépre töltesz le, például a NAS logja megtelik a letöltött videók bejegyzéseivel. Ennél a beállításnál kijelölhetsz egy mappát, ahova az ideiglenes fájlok kerülnek, így a célmappába csak a kész videó lesz átmásolva. Az ideiglenes fájlok automatikusan törlődnek a videó sikeres letöltése és megszakítás után.")}>
  <SegmentedControl value={s.temp_local ? "local" : "folder"} onchange={(v) => updateSettings({ temp_local: v === "local" })}
    options={[["local", t("Ideiglenes mappában")], ["folder", t("Célmappában")]]} />
  {#if s.temp_local}
    <div class="temp">
      <span class="path">{tempInfo}</span>
      <div class="btns">
        <button class="btn secondary sm" onclick={chooseTemp}>{t("Mappa…")}</button>
        <button class="btn secondary sm" disabled={!s.temp_dir} onclick={() => updateSettings({ temp_dir: null })}>{t("Alap")}</button>
      </div>
    </div>
  {/if}
</Card>

<Card title={t("Fájlnév")} info={t("Ebből áll össze a letöltött fájl neve. A felbontás (például 1080p) videónál mindig a végére kerül, így ugyanaz a videó két minőségben nem írja felül egymást. A már letöltött fájlok neve nem változik.")}>
  <Select value={s.name_style} onchange={(v) => updateSettings({ name_style: v })} options={NAME_STYLES} />
  <p class="card-note">{nameExample}</p>
</Card>

<Card title={t("Adatok beégetése a fájlba")} info={t("A letöltött fájlba belekerül a borítókép, a cím, az előadó vagy a feltöltő, videónál a fejezetek is. Így a zenelejátszók és a médiaszerverek (például Plex, Jellyfin) szépen megjelenítik.")}>
  {#snippet aside()}<OnOff value={s.embed_metadata} onchange={(on) => updateSettings({ embed_metadata: on })} />{/snippet}
</Card>

<SponsorBlockCard />

<Card title={t("Böngésző sütik használata")} info={t("Ezt alapból hagyd a „Nincs” lehetőségen. Csak akkor válts, ha egy oldal bejelentkezést vagy sütit kér a tartalmak megjelenítéséhez.")}>
  <Select value={s.cookie_browser} onchange={(v) => updateSettings({ cookie_browser: v })}
    options={BROWSERS.map((b): [string, string] => [b, b === "Nincs" ? t("Nincs") : browserLabel(b)])} />
  <p class="card-note">{t("Csak a gépen talált böngészők látszanak.")}</p>
</Card>

<style>
  .temp { display: flex; align-items: flex-start; justify-content: space-between; gap: 10px; margin-top: 10px; }
  .temp .path { font-size: 12px; white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; }
  .temp .btns { display: flex; gap: 6px; flex: none; }
</style>
