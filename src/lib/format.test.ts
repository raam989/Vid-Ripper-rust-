// Tests of format.ts (ported from the Python tests test_parse_timecode, test_clip_suffix,
// test_explain_error, test_is_youtube_url) and some new ones. Run: npm test
import { describe, expect, it, vi } from "vitest";

// The app state uses a Svelte "rune" and talks to Tauri; a plain object is enough for the test.
vi.mock("./app.svelte", () => ({ app: { platform: "mac", settings: {} } }));

import {
  clipSuffix, clock, explainError, extractLinks, formatSize, isYoutubeUrl, normUrl,
  parseNumber, parseTimecode,
} from "./format";

describe("időkód", () => {
  it("parseTimecode", () => {
    expect(parseTimecode("90")).toBe(90);
    expect(parseTimecode("1:30")).toBe(90);
    expect(parseTimecode("1:02:03")).toBe(3723);
    expect(parseTimecode("1.30")).toBe(90);
    expect(parseTimecode("1:75")).toBeNull();
    expect(parseTimecode("abc")).toBeNull();
    expect(parseTimecode("")).toBeNull();
  });

  it("clipSuffix", () => {
    expect(clipSuffix(90, 165)).toBe("_1m30s-2m45s");
    expect(clipSuffix(3725, 3800)).toBe("_1h02m05s-1h03m20s");
  });

  it("clock", () => {
    expect(clock(5)).toBe("0:05");
    expect(clock(754)).toBe("12:34");
    expect(clock(3723)).toBe("1:02:03");
  });
});

describe("hibamagyarázat", () => {
  it("tele lemez: nem érdemes újrapróbálni", () => {
    const [, retry] = explainError("ERROR: [Errno 28] No space left on device");
    expect(retry).toBe(false);
  });

  it("429: újrapróbálható, a szövegben a kód", () => {
    const [text, retry] = explainError("HTTP Error 429: Too Many Requests");
    expect(retry).toBe(true);
    expect(text).toContain("429");
  });

  it("ismeretlen hibánál a sütik böngészőjére is utal", () => {
    const [text] = explainError("valami furcsa", "Chrome");
    expect(text).toContain("Chrome");
  });

  it("a részletek legfeljebb 300 karakter", () => {
    const [text] = explainError("x".repeat(1000));
    const detail = text.split("Részletek: ")[1];
    expect(detail.length).toBe(300);
  });
});

describe("linkek", () => {
  it("isYoutubeUrl", () => {
    expect(isYoutubeUrl("https://www.youtube.com/watch?v=x")).toBe(true);
    expect(isYoutubeUrl("https://youtu.be/x")).toBe(true);
    expect(isYoutubeUrl("https://music.youtube.com/watch?v=x")).toBe(true);
    expect(isYoutubeUrl("https://notyoutube.com/x")).toBe(false);
    expect(isYoutubeUrl("nem link")).toBe(false);
  });

  it("extractLinks: sorrendben, ismétlés nélkül", () => {
    const text = "nézd: https://a.hu/1 és https://b.hu/2\nmeg https://a.hu/1";
    expect(extractLinks(text)).toEqual(["https://a.hu/1", "https://b.hu/2"]);
  });

  it("normUrl: gépnév kisbetűvel, # és záró / nélkül", () => {
    expect(normUrl("https://WWW.Example.com/Video/#t=5")).toBe("https://www.example.com/Video");
    expect(normUrl("https://a.hu/x")).toBe(normUrl("https://A.hu/x/"));
  });
});

describe("számok", () => {
  it("parseNumber: vessző és mértékegység", () => {
    expect(parseNumber("2,5")).toBe(2.5);
    expect(parseNumber("10 MB/s")).toBe(10);
    expect(parseNumber("")).toBeNull();
    expect(parseNumber("sok")).toBeNull();
  });

  it("formatSize", () => {
    expect(formatSize(1024 * 1024 * 5, true)).toBe("5.0 MB");
    expect(formatSize(1024 * 1024 * 250, false)).toBe("~250 MB");
    expect(formatSize(1024 ** 3 * 2, true)).toBe("2.00 GB");
  });
});
