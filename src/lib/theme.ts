// Themes and palettes, unchanged from the Python version. The colors go onto the page as CSS
// variables (--BG, --ACCENT ...), the components use these.

export type Mode = "dark" | "light";
type Neutrals = Record<string, string>;

const NEUTRALS: Record<string, Neutrals> = {
  "PH|dark": { BG: "#1c1c1e", PANEL: "#2a2a2d", BORDER: "#3d3d41", CONTROL: "#38383c", CONTROL_HOVER: "#47474c", TEXT: "#f2f2f4", GREY: "#9d9da3", DANGER: "#ff6961", DISABLED_BG: "#313134", DISABLED_FG: "#737378", SCROLL: "#58585d", CHIP: "#35353a", SEG_TRACK: "#222225", SEG_SEL: "#5a5a60", SIDEBAR: "#232326" },
  "PH|light": { BG: "#f4f4f6", PANEL: "#ffffff", BORDER: "#dddde2", CONTROL: "#fbfbfc", CONTROL_HOVER: "#e8e8ed", TEXT: "#1d1d1f", GREY: "#6e6e73", DANGER: "#d70015", DISABLED_BG: "#e6e6eb", DISABLED_FG: "#a3a3a8", SCROLL: "#c2c2c7", CHIP: "#efeff4", SEG_TRACK: "#e3e3e9", SEG_SEL: "#fdfdfe", SIDEBAR: "#ebebef" },
  "YT|dark": { BG: "#0f0f0f", PANEL: "#1e1e1e", BORDER: "#333333", CONTROL: "#272727", CONTROL_HOVER: "#3a3a3a", TEXT: "#f1f1f1", GREY: "#aaaaaa", DANGER: "#ff4e45", DISABLED_BG: "#222222", DISABLED_FG: "#717171", SCROLL: "#4d4d4d", CHIP: "#2c2c2c", SEG_TRACK: "#181818", SEG_SEL: "#505050", SIDEBAR: "#141414" },
  "YT|light": { BG: "#f9f9f9", PANEL: "#ffffff", BORDER: "#e5e5e5", CONTROL: "#f2f2f2", CONTROL_HOVER: "#e4e4e6", TEXT: "#0f0f0f", GREY: "#606060", DANGER: "#c00010", DISABLED_BG: "#ececec", DISABLED_FG: "#a0a0a0", SCROLL: "#c8c8c8", CHIP: "#efefef", SEG_TRACK: "#e9e9e9", SEG_SEL: "#fefefe", SIDEBAR: "#f1f1f1" },
  "TV|dark": { BG: "#0e0e10", PANEL: "#18181b", BORDER: "#2f2f35", CONTROL: "#26262c", CONTROL_HOVER: "#35353b", TEXT: "#efeff1", GREY: "#adadb8", DANGER: "#ff6b6b", DISABLED_BG: "#1f1f23", DISABLED_FG: "#6e6e78", SCROLL: "#45454d", CHIP: "#2a2a30", SEG_TRACK: "#131315", SEG_SEL: "#4a4a52", SIDEBAR: "#1a1a1e" },
  "TV|light": { BG: "#f7f7f8", PANEL: "#ffffff", BORDER: "#dedee3", CONTROL: "#f2f2f4", CONTROL_HOVER: "#e6e6ea", TEXT: "#0e0e10", GREY: "#53535f", DANGER: "#d4152e", DISABLED_BG: "#ececef", DISABLED_FG: "#a3a3ad", SCROLL: "#c4c4cc", CHIP: "#efeff2", SEG_TRACK: "#e8e8ec", SEG_SEL: "#fdfdfe", SIDEBAR: "#efeff1" },
  "VD-mac|dark": { BG: "#1e1e1e", PANEL: "#2c2c2e", BORDER: "#414144", CONTROL: "#3a3a3c", CONTROL_HOVER: "#4a4a4d", TEXT: "#f5f5f7", GREY: "#a1a1a6", DANGER: "#ff6961", DISABLED_BG: "#343437", DISABLED_FG: "#76767b", SCROLL: "#5a5a5e", CHIP: "#3a3a3d", SEG_TRACK: "#2d2d30", SEG_SEL: "#636366", SIDEBAR: "#262628" },
  "VD-mac|light": { BG: "#f2f2f7", PANEL: "#ffffff", BORDER: "#dcdce1", CONTROL: "#fcfcfd", CONTROL_HOVER: "#e9e9ee", TEXT: "#1d1d1f", GREY: "#6e6e73", DANGER: "#d70015", DISABLED_BG: "#e5e5ea", DISABLED_FG: "#a1a1a6", SCROLL: "#c1c1c6", CHIP: "#f0f0f5", SEG_TRACK: "#e4e4ea", SEG_SEL: "#fdfdfe", SIDEBAR: "#e8e8ed" },
  "VD-win|dark": { BG: "#202020", PANEL: "#2b2b2b", BORDER: "#3b3b3b", CONTROL: "#2d2d2d", CONTROL_HOVER: "#383838", TEXT: "#fefefe", GREY: "#a6a6a6", DANGER: "#ff99a4", DISABLED_BG: "#262626", DISABLED_FG: "#6d6d6d", SCROLL: "#5d5d5d", CHIP: "#323232", SEG_TRACK: "#1c1c1c", SEG_SEL: "#454545", SIDEBAR: "#1b1b1b" },
  "VD-win|light": { BG: "#f3f3f3", PANEL: "#fbfbfb", BORDER: "#e5e5e5", CONTROL: "#fdfdfd", CONTROL_HOVER: "#efefef", TEXT: "#1b1b1b", GREY: "#5f5f5f", DANGER: "#c42b1c", DISABLED_BG: "#ebebeb", DISABLED_FG: "#a0a0a0", SCROLL: "#8a8a8a", CHIP: "#f6f6f6", SEG_TRACK: "#e8e8e8", SEG_SEL: "#fffffe", SIDEBAR: "#eeeeee" },
  "VD-linux|dark": { BG: "#222226", PANEL: "#2e2e32", BORDER: "#3f3f44", CONTROL: "#38383d", CONTROL_HOVER: "#45454b", TEXT: "#fdfdfd", GREY: "#9a9a9f", DANGER: "#ff7b63", DISABLED_BG: "#2a2a2e", DISABLED_FG: "#6f6f74", SCROLL: "#5c5c61", CHIP: "#333338", SEG_TRACK: "#1d1d20", SEG_SEL: "#55555b", SIDEBAR: "#29292d" },
  "VD-linux|light": { BG: "#fafafb", PANEL: "#ffffff", BORDER: "#dedee2", CONTROL: "#f6f6f7", CONTROL_HOVER: "#e8e8eb", TEXT: "#323233", GREY: "#77767b", DANGER: "#c01c28", DISABLED_BG: "#ececee", DISABLED_FG: "#a6a6aa", SCROLL: "#c0bfc4", CHIP: "#f0f0f2", SEG_TRACK: "#e6e6e9", SEG_SEL: "#fefefe", SIDEBAR: "#ebebed" },
};

const ACCENTS: Record<string, string> = {
  "PH|dark": "#ff9001", "PH|light": "#e67e00", "YT|dark": "#ff0033", "YT|light": "#e5002d",
  "TV|dark": "#9146ff", "TV|light": "#772ce8", "VD-mac|dark": "#0a84ff", "VD-mac|light": "#007aff",
  "VD-win|dark": "#4cc2ff", "VD-win|light": "#005fb8", "VD-linux|dark": "#3584e4", "VD-linux|light": "#3584e4",
};

const THEME_RADIUS: Record<string, number> = { PH: 10, YT: 5, TV: 6, "VD-mac": 9, "VD-win": 5, "VD-linux": 9 };

/** Theme names in the picker (the label is translated with t()). */
export const THEME_STYLES: [string, string][] = [["VD", "Alap"], ["PH", "Narancs"], ["YT", "Piros"], ["TV", "Lila"]];

const hex = (c: string) => [1, 3, 5].map((i) => parseInt(c.slice(i, i + 2), 16));

/** Mix of a and b: t=0 is a, t=1 is b. */
export function mix(a: string, b: string, t: number): string {
  const x = hex(a), y = hex(b);
  return "#" + x.map((v, i) => Math.round(v + (y[i] - v) * t).toString(16).padStart(2, "0")).join("");
}

export function luma(c: string): number {
  const [r, g, b] = hex(c).map((v) => v / 255);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

export function buildPalette(key: string, mode: Mode, accent?: string | null): Record<string, string> {
  const dark = mode === "dark";
  const pal: Record<string, string> = { ...NEUTRALS[`${key}|${mode}`] };
  const acc = (accent || ACCENTS[`${key}|${mode}`]).toLowerCase();
  pal.ACCENT = acc;
  pal.ACCENT_HOVER = dark ? mix(acc, "#ffffff", 0.14) : mix(acc, "#000000", 0.1);
  pal.ACCENT_FG = luma(acc) < 0.55 ? "#ffffff" : "#1b1b1e";
  pal.ACCENT_TEXT = dark ? mix(acc, "#ffffff", 0.25) : mix(acc, "#000000", 0.12);
  pal.NAV_SEL = mix(pal.SIDEBAR, acc, dark ? 0.22 : 0.16);
  pal.NAV_ACCENT = pal.ACCENT_TEXT;
  pal.OK = dark ? "#30d158" : "#248a3d"; // ok_color(): the green "● New" mark
  return pal;
}

export interface Appearance { mode: Mode; accent: string | null }

/** From the chosen theme (style), mode (dark/light/system) and the system settings. */
export function themeFor(style: string, mode: string, platform: string, sys: Appearance) {
  const real: Mode = mode === "system" ? sys.mode : mode === "light" ? "light" : "dark";
  const key = style === "VD" ? `VD-${platform}` : style in { PH: 1, YT: 1, TV: 1 } ? style : "PH";
  // the VD theme uses the system accent color
  const palette = buildPalette(key, real, style === "VD" ? sys.accent : null);
  return { palette, radius: THEME_RADIUS[key] ?? 8, mode: real };
}

export function applyTheme(theme: ReturnType<typeof themeFor>) {
  const root = document.documentElement;
  for (const [k, v] of Object.entries(theme.palette)) root.style.setProperty(`--${k}`, v);
  root.style.setProperty("--radius", `${theme.radius}px`);
  root.style.colorScheme = theme.mode; // the system's own controls (e.g. dropdown lists) follow too
}
