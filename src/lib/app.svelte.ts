// Shared app state. `$state` (a Svelte 5 "rune") gives a reactive object: when a field changes,
// every component using it re-renders.
import { invoke } from "@tauri-apps/api/core";
import type { Appearance } from "./theme";
import { setLanguage } from "./i18n";

export type Page = "dl" | "hist" | "set";
export type Settings = Record<string, any>;

interface Boot {
  version: string;
  is_dev: boolean;
  platform: "mac" | "win" | "linux";
  language: string;
  settings: Settings;
  appearance: Appearance;
  data_dir: string;
  queue: any[];
  history: any[];
  thumb_dir: string;
}

export const app = $state({
  ready: false,
  version: "",
  isDev: false,
  platform: "mac" as Boot["platform"],
  language: "hu",
  settings: {} as Settings,
  appearance: { mode: "dark", accent: null } as Appearance,
  page: "dl" as Page,
  dialog: null as null | "changelog" | "about" | "search",
  /** after a page change, scroll to this element (e.g. the yt-dlp card from the red bar) */
  scrollTo: null as string | null,
  /** the new public version number, if any (checked once at startup) */
  newVersion: null as string | null,
});

export async function boot(): Promise<Boot> {
  const b = await invoke<Boot>("boot");
  app.version = b.version;
  app.isDev = b.is_dev;
  app.platform = b.platform;
  app.language = b.language;
  setLanguage(b.language); // texts are created after this, so it must come before ready
  app.settings = b.settings;
  app.appearance = b.appearance;
  app.ready = true;
  return b;
}

// Saves run one after another (on the Rust side they run on background threads; in parallel their
// order could swap and an older value would stick), and only the latest reply is used: an earlier
// reply would otherwise undo a value changed meanwhile.
let settingsChain: Promise<unknown> = Promise.resolve();
let settingsSeq = 0;

/** Only the changed keys are sent; the Rust side validates, saves and returns them. */
export async function updateSettings(patch: Settings) {
  Object.assign(app.settings, patch); // shows at once, saving happens in the background
  const seq = ++settingsSeq;
  const run = settingsChain.then(() => invoke<Settings>("update_settings", { patch }));
  settingsChain = run.catch(() => {});
  const saved = await run;
  if (seq === settingsSeq) app.settings = saved;
}

export async function refreshAppearance() {
  const a = await invoke<Appearance>("system_appearance");
  if (a.mode !== app.appearance.mode || a.accent !== app.appearance.accent) app.appearance = a;
}

