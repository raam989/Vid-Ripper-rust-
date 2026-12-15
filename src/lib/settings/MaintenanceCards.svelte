<script lang="ts">
  // MAINTENANCE: updating deno and yt-dlp, What's new, and outside Mac the About.
  import { app } from "../app.svelte";
  import { t } from "../i18n";
  import { anyNewer, checkUpdate, installUpdate, TOOLS, updates } from "../updates.svelte";
  import Card from "../components/Card.svelte";
</script>

<div id="ytdlp-card">
  <Card title={t("deno és yt-dlp frissítése")} info={t("A letöltő két segédprogramja, amelyeket időnként frissíteni kell: a yt-dlp végzi a letöltéseket, a deno pedig a YouTube-videókhoz kell (a yt-dlp ezzel olvassa ki az oldalból a videó adatait). Az app induláskor és 6 óránként megnézi, van-e újabb verziójuk. Ha van, a Letöltőn piros sáv jelzi, és itt egy kattintással letöltheted és telepítheted; újraindítás nem kell.")}>
    {#each TOOLS as [key, name] (key)}
      <div class="ver">
        <span class="name">{name}</span>
        <span>{updates[key].current || t("ismeretlen")}</span>
        {#if updates[key].newer}<span class="accent">{t("(új verzió: {latest})", { latest: updates[key].latest })}</span>{/if}
      </div>
    {/each}
    {#if updates.status}<p class="status">{updates.status}</p>{/if}
    <div class="btns">
      <button class="btn secondary" disabled={updates.checking || updates.busy} onclick={() => checkUpdate(true)}>{t("Frissítés keresése")}</button>
      <button class="btn primary" disabled={!anyNewer() || updates.busy || updates.checking} onclick={installUpdate}>{t("Frissítés letöltése")}</button>
    </div>
  </Card>
</div>


<Card title={t("Újdonságok")} info={t("Visszamenőleges verziótörténet az utókor számára.")}>
  <div class="btns">
    <button class="btn secondary" onclick={() => (app.dialog = "changelog")}>{t("Verziótörténet")}</button>
    <!-- on Mac the app menu's "About" item opens it -->
    {#if app.platform !== "mac"}<button class="btn secondary" onclick={() => (app.dialog = "about")}>{t("Névjegy")}</button>{/if}
  </div>
</Card>

<style>
  .ver { display: flex; gap: 10px; margin-top: 6px; font-size: 13px; }
  .ver .name { width: 52px; color: var(--GREY); }
  .accent { color: var(--ACCENT_TEXT); }
  .status { font-size: 12px; margin: 8px 0 0; }
  .btns { display: flex; gap: 10px; margin-top: 10px; }
</style>
