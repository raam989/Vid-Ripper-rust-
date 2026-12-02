<script lang="ts">
  // About: icon, name, versions, short description and the list of features.
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { app } from "../app.svelte";
  import { updates } from "../updates.svelte";
  import { t } from "../i18n";
  import Dialog from "./Dialog.svelte";
  let { onclose }: { onclose: () => void } = $props();
  let icon = $state("");
  onMount(async () => (icon = await invoke<string>("app_icon_png", { style: app.settings.style })));

  const name = app.isDev ? "Vid-Ripper Dev" : "Vid-Ripper";
  const INTRO = "Videó- és zeneletöltő Macre, Windowsra és Linuxra. Bemásolod a linket, a többit az app intézi.";
  // the Python version's list; instead of the "Built-in player" the player here is mpv
  const FEATURES = [
    "Letöltés YouTube-ról és több száz más oldalról, akár 4K-ban és HDR-ben",
    "Zene mentése mp3-ba, választható minőségben",
    "Lejátszási listák és teljes csatornák letöltése, a kívánt videók kiválasztásával",
    "Élő adások felvétele, akár az adás elejétől",
    "Egy videónak csak a kiválasztott része is letölthető",
    "Feliratok letöltése",
    "Szponzorált részek kivágása YouTube videókból (SponsorBlock)",
    "Borítókép, cím és fejezetek a letöltött fájlokban",
    "Egyszerre több letöltés, várakozási sorral",
    "Lejátszás az mpv lejátszóval",
    "Kereshető, rendezhető előzmények, jelszavas védelemmel",
    "Figyelmeztetés a már letöltött linkekre",
    "Kíméletes letöltés NAS-ra",
    "Gyors keresés egy billentyűparanccsal",
    "Négy téma, sötét és világos módban",
    "Magyar, angol és német nyelv",
    "Beépített yt-dlp és deno frissítés",
  ];
</script>

<Dialog {onclose} width={560}>
  <button class="close-x corner" onclick={onclose} aria-label="close">✕</button>
  <div class="head">
    {#if icon}<img src={icon} alt="" width="96" height="96" />{/if}
    <h2>{name}</h2>
    <p class="credit">app by 2six</p>
    <div class="info">
      <span class="k">{t("Alkalmazás verziója")}</span><span>v.{app.version}</span>
      <span class="k">{t("yt-dlp verziója")}</span><span>{updates.ytdlp.current || t("ismeretlen")}</span>
      <span class="k">{t("deno verziója")}</span><span>{updates.deno.current || t("ismeretlen")}</span>
    </div>
  </div>
  <div class="sep"></div>
  <div class="box">
    <p>{t(INTRO)}</p>
    <ul>{#each FEATURES as f}<li>{t(f)}</li>{/each}</ul>
  </div>
</Dialog>

<style>
  .head { display: flex; flex-direction: column; align-items: center; }
  .corner { align-self: flex-end; margin: -8px -10px -14px 0; }
  img { margin-bottom: 10px; }
  h2 { font-size: 18px; margin: 0; }
  .credit { color: var(--GREY); font-size: 13px; margin: 4px 0 12px; }
  .info { display: grid; grid-template-columns: auto auto; gap: 2px 22px; font-size: 13px; }
  .k { color: var(--GREY); }
  .sep { height: 1px; background: var(--BORDER); margin: 14px 0; }
  .box { background: var(--PANEL); border: 1px solid var(--BORDER); padding: 8px 14px; max-height: 340px; overflow-y: auto; font-size: 13px; user-select: text; }
  ul { margin: 0; padding-left: 20px; }
  li { margin-bottom: 3px; }
</style>
