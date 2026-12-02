<script lang="ts">
  // GENERAL: language, theme and appearance, notifications and animations.
  import { invoke } from "@tauri-apps/api/core";
  import { app, updateSettings } from "../app.svelte";
  import { confirm } from "../dialogs.svelte";
  import { confirmQuit } from "../downloads.svelte";
  import { LANGUAGES, t } from "../i18n";
  import { THEME_STYLES } from "../theme";
  import { showToast } from "../toasts.svelte";
  import Card from "../components/Card.svelte";
  import SegmentedControl from "../components/SegmentedControl.svelte";
  import Select from "../components/Select.svelte";
  import OnOff from "./OnOff.svelte";

  const s = $derived(app.settings);
  const langOptions: [string, string][] = [["auto", t("Automatikus (a rendszer nyelve)")], ...Object.entries(LANGUAGES)];
  const ANIMS: [string, string][] = [["fade", t("Áttűnés")], ["slide", t("Beúszás")], ["none", t("Nincs")]];

  async function setLanguage(code: string) {
    if (code === s.language) return;
    await updateSettings({ language: code });
    // before restarting the same question comes as when quitting, if downloads are running or
    // waiting
    if (await confirm(t("Nyelv"), t("Az új nyelv az app újraindítása után lép életbe."), t("Újraindítás most"), t("Később"))
      && (await confirmQuit())) invoke("restart_app");
  }

  // choosing an animation shows a sample notification, so it is visible at once
  async function setToastAnim(v: string) {
    await updateSettings({ toast_anim: v });
    const name = ANIMS.find(([k]) => k === v)?.[1] ?? v;
    showToast({ header: t("Minta"), title: t("Így jelenik meg az értesítés"), message: t("Animáció: {x}", { x: name }) });
  }
</script>

<Card title={t("Nyelv")} info={t("Az alkalmazás nyelve. Automatikus beállításnál a rendszer nyelvét követi, ha az magyar, angol vagy német, egyébként angol. A váltás az app újraindítása után lép életbe.")}>
  <Select value={s.language} onchange={setLanguage} options={langOptions} />
</Card>
<Card title={t("Téma")} info={t("Az alkalmazás témájának kiválasztása.")}>
  <Select value={s.style} onchange={(v) => updateSettings({ style: v })}
    options={THEME_STYLES.map(([k, label]): [string, string] => [k, t(label)])} />
  <SegmentedControl value={s.theme} onchange={(v) => updateSettings({ theme: v })}
    options={[["dark", t("Sötét")], ["light", t("Világos")], ["system", t("Rendszer")]]} />
</Card>
<Card title={t("Értesítések és animációk")} info={t("A letöltések végén az app egy kis értesítést mutat a sarokban, és hangjelzést ad. Ezeket külön kapcsolhatod, és azt is beállíthatod, hogyan jelenjen meg az értesítés. A Könyvtár kártyái animálva nyílnak ki, és közben a bélyegkép is megnő; ezt is kikapcsolhatod.")}>
  <div class="setting-row"><span>{t("Értesítések a letöltések végén")}</span>
    <OnOff value={s.notify_popup} onchange={(on) => updateSettings({ notify_popup: on })} /></div>
  <div class="setting-row"><span>{t("Hangjelzés a letöltések végén")}</span>
    <OnOff value={s.notify_sound} onchange={(on) => updateSettings({ notify_sound: on })} /></div>
  <div class="setting-row"><span>{t("Értesítések animációja")}</span>
    <SegmentedControl inline width="260px" value={s.toast_anim} onchange={setToastAnim} options={ANIMS} /></div>
  <div class="setting-row"><span>{t("Kártyaanimációk a Könyvtárban")}</span>
    <OnOff value={s.card_anim !== false} onchange={(on) => updateSettings({ card_anim: on })} /></div>
</Card>
