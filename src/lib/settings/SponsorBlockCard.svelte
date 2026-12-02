<script lang="ts">
  // SponsorBlock: mode, categories, and in fade mode the times and the label.
  import { app, updateSettings } from "../app.svelte";
  import { parseNumber } from "../format";
  import { t } from "../i18n";
  import { SB_CATEGORIES, SB_MODES } from "../sponsor";
  import Card from "../components/Card.svelte";
  import SegmentedControl from "../components/SegmentedControl.svelte";

  const s = $derived(app.settings);

  function toggleCategory(key: string, on: boolean) {
    const cur: string[] = s.sb_categories ?? [];
    // the list order follows the order of the categories
    updateSettings({ sb_categories: SB_CATEGORIES.map(([k]) => k).filter((k) => (k === key ? on : cur.includes(k))) });
  }

  /** Fade times: a number in seconds, a comma may be the decimal mark; an invalid value keeps the old one. */
  function setSeconds(key: string, text: string, max: number) {
    const n = parseNumber(text);
    updateSettings({ [key]: n !== null && n >= 0 && n <= max ? Math.round(n * 10) / 10 : s[key] });
  }

  const secs = (v: number) => String(v).replace(".", ",");
  const FIELDS: [string, string, number][] = [
    ["sb_fade_before", "Áttűnés a felirat előtt", 5],
    ["sb_card_seconds", "Felirat ideje", 10],
    ["sb_fade_after", "Áttűnés a felirat után", 5],
  ];
</script>

<Card title={t("SponsorBlock")} info={t("A SponsorBlock a nézők által jelölt részeket ismeri YouTube videókban, például a szponzorált részeket vagy a bevezetőket. Ha egy videóban vannak ilyenek, a letöltő oldalon egy pipával kérheted, hogy az app kivágja vagy fejezetként jelölje őket. Itt állíthatod be, mi történjen, és mely részekkel. Áttűnéssel a vágás helyén egy rövid elsötétülés és felirat jelzi, hogy kimaradt valami. Ez lassabb, mert az egész videót újra kell kódolni.")}>
  <SegmentedControl value={s.sb_mode} onchange={(v) => updateSettings({ sb_mode: v })}
    options={SB_MODES.map(([k, label]): [string, string] => [k, t(label)])} />
  <div class="cats">
    {#each SB_CATEGORIES as [key, label] (key)}
      <label class="check"><input type="checkbox" checked={(s.sb_categories ?? []).includes(key)}
        onchange={(e) => toggleCategory(key, e.currentTarget.checked)} />{t(label)}</label>
    {/each}
  </div>
  {#if s.sb_mode === "fade"}
    <div class="fade">
      {#each FIELDS as [key, label, max] (key)}
        <span>{t(label)}</span>
        <div class="field sm num"><input value={secs(s[key])} onchange={(e) => setSeconds(key, e.currentTarget.value, max)} /></div>
        <span class="muted">{t("mp")}</span>
      {/each}
      <span>{t("Felirat szövege")}</span>
      <div class="field sm text"><input value={s.sb_card_text} placeholder={t("Kivágott tartalom")} maxlength="80"
        onchange={(e) => updateSettings({ sb_card_text: e.currentTarget.value })} /></div>
    </div>
    <p class="card-note">{t("Üresen hagyva az alap felirat jelenik meg, az app nyelvén.")}</p>
  {/if}
</Card>

<style>
  .cats { display: grid; grid-template-columns: 1fr 1fr; gap: 4px 12px; margin-top: 10px; }
  .fade { display: grid; grid-template-columns: auto 70px auto; gap: 8px 10px; align-items: center; margin-top: 14px; font-size: 13px; }
  .fade .field { margin: 0; }
  .fade .num input { text-align: center; }
  .fade .text { grid-column: 2 / 4; }
</style>
