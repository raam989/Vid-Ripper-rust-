<script lang="ts">
  // HISTORY: the size of the Library and the protection of the history.
  import { invoke } from "@tauri-apps/api/core";
  import { app } from "../app.svelte";
  import { confirm } from "../dialogs.svelte";
  import { history, setEntries, type Entry } from "../history.svelte";
  import { checkPassword, disableLock, hasLock, LOCK_IDLE_MINUTES, LOCK_MIN_LEN, lockNow, setPassword } from "../lock.svelte";
  import { t } from "../i18n";
  import Card from "../components/Card.svelte";
  import PasswordDialog from "../components/PasswordDialog.svelte";
  import Select from "../components/Select.svelte";

  // ---------- history size ----------
  const HISTORY_LIMITS: [string, string][] = [["0", t("Nincs")], ["25", "25"], ["50", "50"], ["100", "100"], ["all", t("Korlátlan")]];
  let limitKey = $state(String(app.settings.history_limit));

  /** Switching does not clear the list; only a smaller value removes the oldest (after confirming). */
  async function setHistoryLimit(v: string) {
    const value = v === "all" ? "all" : Number(v);
    const cap = value === "all" ? null : value;
    const extra = cap === null ? 0 : Math.max(0, history.entries.length - cap);
    limitKey = v;
    if (extra) {
      const what = cap === 0 ? t("az összes bejegyzés") : t("a {extra} legrégebbi bejegyzés", { extra });
      const ok = await confirm(t("A Könyvtár méretének csökkentése"),
        t("A kisebb méret miatt {what} törlődik a Könyvtárból.\n\nA letöltött fájlok a lemezen megmaradnak.", { what }),
        t("Törlés"), t("Mégse"), true);
      if (!ok) {
        limitKey = String(app.settings.history_limit);
        return;
      }
    }
    setEntries(await invoke<Entry[]>("history_set_limit", { limit: value }));
    app.settings.history_limit = value;
  }

  // ---------- history protection ----------
  let pw: null | "set" | "change" | "disable" = $state(null);

  async function validateSet(v: string[]) {
    if (v[0].length < LOCK_MIN_LEN) return t("A jelszó legalább {lock_min_len} karakter legyen.", { lock_min_len: LOCK_MIN_LEN });
    return v[0] !== v[1] ? t("A két jelszó nem egyezik.") : null;
  }
  async function validateChange(v: string[]) {
    const [ok, msg] = await checkPassword(v[0]);
    if (!ok) return msg;
    if (v[1].length < LOCK_MIN_LEN) return t("Az új jelszó legalább {lock_min_len} karakter legyen.", { lock_min_len: LOCK_MIN_LEN });
    return v[1] !== v[2] ? t("A két új jelszó nem egyezik.") : null;
  }
  async function validateDisable(v: string[]) {
    const [ok, msg] = await checkPassword(v[0]);
    return ok ? null : msg;
  }
  async function onPassword(values: string[] | null) {
    const kind = pw;
    pw = null;
    if (!values) return;
    if (kind === "set") await setPassword(values[0]);
    else if (kind === "change") await setPassword(values[1]);
    else if (kind === "disable") await disableLock();
  }
</script>

<Card title={t("Könyvtár mérete")} info={t("Itt azt állíthatod be, hány bejegyzés szerepeljen a Könyvtárban. Ha a lista megtelt, a legrégebbi bejegyzés automatikusan eltűnik. Ha nagyobb értékről kisebbre állítod, szintén eltűnnek a régebbi bejegyzések.")}>
  <Select value={limitKey} onchange={setHistoryLimit} options={HISTORY_LIMITS} />
</Card>

<Card title={t("Előzmények védelme")} info={t("Jelszóval elrejtheted a Könyvtár oldalt (a futó letöltésekkel együtt) és a korábbi letöltési útvonalak listáját a kíváncsi szemek elől. Az app indítása után és {n} perc tétlenség után újra kéri a jelszót.", { n: LOCK_IDLE_MINUTES })}>
  {#if !hasLock()}
    <p class="card-note">{t("Nincs bekapcsolva")}</p>
    <div class="btns"><button class="btn secondary sm" onclick={() => (pw = "set")}>{t("Jelszó beállítása…")}</button></div>
  {:else}
    <p class="on">{t("Be van kapcsolva")}</p>
    <p class="card-note">{t("Indítás után és {n} perc tétlenség után újra jelszót kér.", { n: LOCK_IDLE_MINUTES })}</p>
    <div class="btns">
      <button class="btn secondary sm" onclick={lockNow}>{t("Zárolás most")}</button>
      <button class="btn secondary sm" onclick={() => (pw = "change")}>{t("Jelszó módosítása…")}</button>
      <button class="btn secondary sm danger-text" onclick={() => (pw = "disable")}>{t("Kikapcsolás…")}</button>
    </div>
  {/if}
</Card>
{#if pw === "set"}
  <PasswordDialog heading={t("Jelszó beállítása")} okText={t("Beállítás")} labels={[t("Új jelszó"), t("Jelszó újra")]}
    message={t("Ezzel zárolhatod az előzményeket. Ha elfelejted, csak az előzmények törlésével lehet visszaállítani.")}
    validate={validateSet} onresult={onPassword} />
{:else if pw === "change"}
  <PasswordDialog heading={t("Jelszó módosítása")} okText={t("Módosítás")}
    labels={[t("Jelenlegi jelszó"), t("Új jelszó"), t("Új jelszó újra")]} validate={validateChange} onresult={onPassword} />
{:else if pw === "disable"}
  <PasswordDialog heading={t("Védelem kikapcsolása")} okText={t("Kikapcsolás")} labels={[t("Jelszó")]} danger
    message={t("A jelszó megadása után az előzmények újra jelszó nélkül elérhetők.")} validate={validateDisable} onresult={onPassword} />
{/if}


<style>
  .on { font-size: 13px; margin: 6px 0 0; }
  .btns { display: flex; gap: 8px; margin-top: 10px; }
</style>
