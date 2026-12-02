// SponsorBlock: categories and modes.
import { app } from "./app.svelte";
import { t } from "./i18n";

/** Category keys and Hungarian names (the name is translated with t()). */
export const SB_CATEGORIES: [string, string][] = [
  ["sponsor", "Szponzor"],
  ["selfpromo", "Saját reklám"],
  ["interaction", "Feliratkozás, like kérése"],
  ["intro", "Bevezető"],
  ["outro", "Zárás, stáblista"],
  ["preview", "Előzetes, összefoglaló"],
  ["filler", "Mellékszál, töltelék"],
  ["music_offtopic", "Nem zenei rész klipben"],
];

export const SB_MODES: [string, string][] = [["remove", "Kivágás"], ["fade", "Kivágás áttűnéssel"], ["mark", "Fejezetként jelölés"]];

export const sbMode = (): string => app.settings.sb_mode ?? "remove";
export const sbCategories = (): string[] => app.settings.sb_categories ?? [];

/** Label of the checkbox, by mode. */
export const sbCheckLabel = () => (sbMode() === "mark" ? t("Jelölt részek fejezetként") : t("Jelölt részek kivágása"));

/** [count, total length in seconds] for the selected categories. */
export function sponsorSummary(segments: [string, number, number][]): [number, number] {
  const cats = sbCategories();
  const picked = segments.filter(([c]) => cats.includes(c));
  return [picked.length, picked.reduce((sum, [, s, e]) => sum + (e - s), 0)];
}

/** Names of the (selected) categories found in the video, lower case, in list order. */
export function sponsorCatNames(segments: [string, number, number][]): string {
  const cats = sbCategories();
  const found = new Set(segments.map(([c]) => c).filter((c) => cats.includes(c)));
  return SB_CATEGORIES.filter(([k]) => found.has(k)).map(([, name]) => t(name).toLowerCase()).join(", ");
}
