<script lang="ts">
  // When locked, this covers the Library page.
  import { onMount } from "svelte";
  import { confirm } from "../dialogs.svelte";
  import { setEntries } from "../history.svelte";
  import { resetLock, tryUnlock } from "../lock.svelte";
  import { t } from "../i18n";

  let password = $state("");
  let msg = $state("");
  let input: HTMLInputElement | undefined = $state();
  onMount(() => setTimeout(() => input?.focus(), 50));

  async function unlock() {
    msg = await tryUnlock(password);
    password = "";
  }

  async function forgot() {
    const ok = await confirm(t("Elfelejtett jelszó"),
      t("A jelszó visszaállításával az összes előzmény és a hozzájuk tartozó bélyegképek véglegesen törlődnek, és a jelszavas védelem kikapcsol.\n\nFolytatod?"),
      t("Törlés és visszaállítás"), t("Mégse"), true);
    if (!ok) return;
    await resetLock();
    setEntries([]);
  }
</script>

<div class="overlay">
  <h2>{t("Az előzmények zárolva vannak")}</h2>
  <p class="sub">{t("Add meg a jelszót a megtekintésükhöz.")}</p>
  <div class="field"><input bind:this={input} type="password" bind:value={password} onkeydown={(e) => e.key === "Enter" && unlock()} /></div>
  {#if msg}<p class="err">{msg}</p>{/if}
  <button class="btn primary" onclick={unlock}>{t("Feloldás")}</button>
  <button class="forgot" onclick={forgot}>{t("Elfelejtett jelszó")}</button>
</div>

<style>
  .overlay { display: flex; flex-direction: column; align-items: center; padding-top: 18vh; }
  h2 { font-size: 18px; margin: 0; }
  .sub { color: var(--GREY); font-size: 13px; margin: 6px 0 18px; }
  .field { width: 300px; height: 38px; margin: 0; }
  .err { margin: 10px 0 0; max-width: 300px; text-align: center; }
  .btn { width: 300px; height: 36px; margin-top: 10px; }
  .forgot { background: none; border: 0; color: var(--ACCENT_TEXT); text-decoration: underline; font: 12px var(--font); margin-top: 16px; cursor: pointer; }
</style>
