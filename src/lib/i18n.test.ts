// Every t("...") text must have an English and a German translation. Run: npm test. Only checks
// texts written directly, not ones coming from tables (e.g. theme names).
import { describe, expect, it } from "vitest";
import en from "./i18n/en.json";
import de from "./i18n/de.json";

// All .ts and .svelte files under src/ as text (read by Vite, without the test files).
const SOURCES = import.meta.glob(["/src/**/*.{ts,svelte}", "!/src/**/*.test.ts"], {
  query: "?raw", import: "default", eager: true,
}) as Record<string, string>;

function usedKeys(): Map<string, string> {
  const keys = new Map<string, string>();
  const re = /\bt\(\s*"((?:[^"\\]|\\.)*)"/g;
  for (const [file, text] of Object.entries(SOURCES)) {
    for (const m of text.matchAll(re)) {
      const key = JSON.parse(`"${m[1]}"`);
      if (!keys.has(key)) keys.set(key, file);
    }
  }
  return keys;
}

describe("fordítások", () => {
  const keys = usedKeys();

  it("van mit ellenőrizni", () => {
    expect(keys.size).toBeGreaterThan(300);
  });

  for (const [code, table] of [["en", en], ["de", de]] as const) {
    it(`minden szöveg megvan: ${code}`, () => {
      const missing = [...keys].filter(([k]) => !(k in table)).map(([k, f]) => `${f}: ${k}`);
      expect(missing).toEqual([]);
    });

    it(`a {helyőrzők} egyeznek: ${code}`, () => {
      const names = (s: string) => [...s.matchAll(/\{(\w+)\}/g)].map((m) => m[1]).sort();
      const wrong = [...keys]
        .filter(([k]) => k in table)
        .filter(([k]) => names(k).join() !== names((table as Record<string, string>)[k]).join())
        .map(([k]) => k);
      expect(wrong).toEqual([]);
    });
  }
});
