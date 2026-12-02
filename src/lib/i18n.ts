// UI texts are written in Hungarian in the code; the key is the Hungarian text. The English and
// German translations are in i18n/en.json and i18n/de.json. A text without a translation stays
// Hungarian.
import en from "./i18n/en.json";
import de from "./i18n/de.json";

export const LANGUAGES: Record<string, string> = { hu: "Magyar", en: "English", de: "Deutsch" };

const TABLES: Record<string, Record<string, string>> = { en, de };
let table: Record<string, string> = {};
let current = "hu";

export function setLanguage(code: string) {
  current = code in LANGUAGES ? code : "en";
  table = TABLES[current] ?? {};
  document.documentElement.lang = current;
}

export function lang() {
  return current;
}

/** The text in the selected language; `params` fill the {name} placeholders. */
export function t(text: string, params?: Record<string, string | number>): string {
  let out = table[text] ?? text;
  if (params) {
    for (const [k, v] of Object.entries(params)) out = out.replaceAll(`{${k}}`, String(v));
  }
  return out;
}
