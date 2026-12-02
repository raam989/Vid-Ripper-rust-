<script lang="ts">
  // Settings: cards in groups. The cards are in the lib/settings/ folder, one file per group.
  import { app } from "../app.svelte";
  import { t } from "../i18n";
  import { loadVersions } from "../updates.svelte";
  import DownloadCards from "../settings/DownloadCards.svelte";
  import GeneralCards from "../settings/GeneralCards.svelte";
  import HistoryCards from "../settings/HistoryCards.svelte";
  import MaintenanceCards from "../settings/MaintenanceCards.svelte";

  // when arriving on the page the yt-dlp version should be fresh (it may have been updated
  // meanwhile)
  $effect(() => {
    if (app.page === "set") loadVersions();
  });
</script>

<h1>{t("Beállítások")}</h1>
<p class="sub">{t("Nyelv, megjelenés, értesítések, letöltés, előzmények és védelem")}</p>

<div class="group-title first">{t("ÁLTALÁNOS")}</div>
<GeneralCards />
<div class="group-title">{t("LETÖLTÉS")}</div>
<DownloadCards />
<div class="group-title">{t("ELŐZMÉNYEK")}</div>
<HistoryCards />
<div class="group-title">{t("KARBANTARTÁS")}</div>
<MaintenanceCards />

<style>
  .first { margin-top: 4px; }
</style>
