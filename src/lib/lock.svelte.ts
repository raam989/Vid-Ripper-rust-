// Password protection of the history. When locked, a cover hides the whole Library page (running
// downloads too); the password is asked after startup and after 4 minutes of inactivity. While
// locked: no arrow in the sidebar, notifications show only the app name instead of the video title
// and image, earlier folders are hidden on the Downloader, and the duplicate warning is off.
import { invoke } from "@tauri-apps/api/core";
import { app, type Settings } from "./app.svelte";
import { t } from "./i18n";

export const LOCK_IDLE_MINUTES = 4; // ask for the password again after this much inactivity (fixed)
const LOCK_MAX_FAILS = 5; // a short wait after this many wrong tries
const LOCK_WAIT_SECONDS = 30;
export const LOCK_MIN_LEN = 4;

export const lock = $state({ locked: false });
let fails = 0;
let blockedUntil = 0;
let lastActivity = Date.now();

export const hasLock = () => !!app.settings.history_lock;

/** At startup: locked if there is a password. */
export function initLock() {
  lock.locked = hasLock();
  for (const ev of ["mousemove", "mousedown", "keydown", "wheel"]) {
    window.addEventListener(ev, () => (lastActivity = Date.now()), { passive: true });
  }
  // lock again after the inactivity time (if the page is open, the cover appears at once)
  setInterval(() => {
    if (hasLock() && !lock.locked && Date.now() - lastActivity > LOCK_IDLE_MINUTES * 60_000) lock.locked = true;
  }, 5000);
}

export function lockNow() {
  if (hasLock()) lock.locked = true;
}

/** [ok, error message]. After many wrong tries there is a short wait. */
export async function checkPassword(password: string): Promise<[boolean, string]> {
  const now = Date.now();
  if (now < blockedUntil) {
    return [false, t("Túl sok hibás próba. Próbáld újra {wait} mp múlva.", { wait: Math.ceil((blockedUntil - now) / 1000) })];
  }
  if (hasLock() && (await invoke<boolean>("lock_check", { password }))) {
    fails = 0;
    return [true, ""];
  }
  fails++;
  if (fails >= LOCK_MAX_FAILS) {
    fails = 0;
    blockedUntil = now + LOCK_WAIT_SECONDS * 1000;
    return [false, t("Hibás jelszó. {lock_wait_seconds} mp várakozás következik.", { lock_wait_seconds: LOCK_WAIT_SECONDS })];
  }
  return [false, t("Hibás jelszó.")];
}

export async function tryUnlock(password: string): Promise<string> {
  const [ok, msg] = await checkPassword(password);
  if (!ok) return msg;
  lock.locked = false;
  lastActivity = Date.now();
  return "";
}

export async function setPassword(password: string) {
  app.settings = await invoke<Settings>("lock_set", { password });
  lock.locked = false; // just set, so it stays open until the next lock
  lastActivity = Date.now();
}

export async function disableLock() {
  app.settings = await invoke<Settings>("lock_clear");
  lock.locked = false;
}

/** Forgotten password: the history is deleted, password protection ends. */
export async function resetLock() {
  app.settings = await invoke<Settings>("lock_reset");
  lock.locked = false;
}
