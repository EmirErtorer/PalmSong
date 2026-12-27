// The app's colours: ready-made themes and one's own. A theme is a few chosen colours; every other
// shade is worked out from them, so any choice gives a whole look. They're kept in this computer's
// local storage so they apply before the first paint; other windows follow live.
import { useSyncExternalStore } from "react";
import { atLight, contrast, fromHex, fromLab, toLab } from "./colour";
import { tx } from "../i18n";

export type Mode = "dark" | "light";
/** The dots on the 3D controller, one colour for each part of a song. */
export type PadPart = "padVoice" | "padInst" | "padBass" | "padDrums";
export type Part = "accent" | "second" | "background" | "text" | "words" | "voice" | "inst" | "bass" | "drums" | "singer1" | "singer2" | "singer3" | PadPart;
/** The colours someone chose. What's missing is worked out. */
export type Chosen = { accent: string } & Partial<Record<Part, string>>;
export type Palette = Record<Part, string>;

/** One look for dark and one for light. A missing one is made from the other. */
export interface Theme {
  id: string;
  name: string;
  dark?: Chosen;
  light?: Chosen;
}

/** PalmSong's own colours: the default. The same as in tokens.css, which has every shade of it. */
export const DEFAULT = "cherry";
const CHERRY: Record<Mode, Chosen> = {
  dark: { accent: "#ff3d7f", second: "#19c4d6", background: "#120c0d", text: "#f4ecea", inst: "#ffb45e", bass: "#19e6e0", singer1: "#3dffbd" },
  light: { accent: "#e8195e", second: "#007f8a", background: "#f6ecea", text: "#1d1112", inst: "#e08a2e", bass: "#008f98", singer1: "#00875f" },
};

export const THEMES: Theme[] = [
  { id: DEFAULT, name: tx("Cherry"), ...CHERRY },
  { id: "sunset", name: tx("Sunset"), dark: { accent: "#ff7a4d", second: "#a83279", background: "#150c12", inst: "#ffc9a3", bass: "#c03a8c" } },
  { id: "amber", name: tx("Amber"), dark: { accent: "#ffb133", second: "#cf5a12", background: "#120e08", inst: "#ffe3b0", bass: "#e0561f" } },
  { id: "palm", name: tx("Palm"), dark: { accent: "#4fdd8c", second: "#178a50", background: "#0a110d", inst: "#e3e68f", bass: "#1fa564" } },
  { id: "ocean", name: tx("Ocean"), dark: { accent: "#4db5ff", second: "#1f6fe0", background: "#0a0f14", inst: "#ffd08a", bass: "#3f6bff" } },
  { id: "violet", name: tx("Violet"), dark: { accent: "#b18cff", second: "#6f3fe0", background: "#0f0c16", inst: "#ffb3d9", bass: "#7a55ff" } },
  { id: "graphite", name: tx("Graphite"), dark: { accent: "#ececee", second: "#8b8b92", background: "#0e0e10", voice: "#ff4f8b", inst: "#ffb547", bass: "#7a63ff" } },
];

/** The logo in PalmSong's own colours. The same as in tokens.css. */
export const LOGO: Record<Mode, { sun: string; song: string }> = { dark: { sun: "#ffb45e", song: "#19e6e0" }, light: { sun: "#ff9a3d", song: "#00a5ad" } };

/** The theme that follows the cover of what plays. PalmSong's own until there is one (coverColours.ts). */
export const COVER = "cover";

/** The Score's and the Glow's colours: four hues that can't be mixed up, on their own dark
 *  backdrop (so they read the same in the light theme). They follow a theme's own layer colours. */
const SCENE = { voice: "#ff4f8b", inst: "#ffb547", bass: "#19e6e0", drums: "#f4f1ec", text: "#9a8f92" };
export const MUSIC = { ...SCENE };

const hue = (hex: string) => {
  const [, a, b] = toLab(hex);
  return { h: Math.atan2(b, a), strong: Math.hypot(a, b) };
};

/** A colour moved lighter or darker until it stands out enough from what's behind it. */
export function readable(hex: string, on: string, enough: number): string {
  const up = toLab(on)[0] < 0.6;
  let out = hex;
  for (let L = toLab(hex)[0]; contrast(out, on) < enough && L > 0 && L < 1; L += up ? 0.02 : -0.02) out = atLight(hex, L);
  return out;
}

/** Part of the way from one colour to another. */
export function mix(from: string, to: string, part: number): string {
  const [a, b] = [toLab(from), toLab(to)];
  return fromLab([0, 1, 2].map((i) => a[i] + (b[i] - a[i]) * part) as [number, number, number]);
}

/** How far apart two hues are, at most half a turn. */
const apart = (a: number, b: number) => Math.abs(Math.atan2(Math.sin(a - b), Math.cos(a - b)));

/** Singers' colours that can't be taken for the first singer's, which is the accent. */
function singers(accent: string, on: string): string[] {
  const own = hue(accent);
  const far = (hex: string) => own.strong < 0.04 || apart(own.h, hue(hex).h) > 0.6;
  return ["#3dffbd", "#7cc8ff", "#b59cff", "#ffb547", "#ff9ecb"].filter(far).slice(0, 3).map((c) => readable(c, on, 3.5));
}

/** Every colour of a theme that can be chosen, with the missing ones worked out. */
function complete(c: Chosen, mode: Mode): Palette {
  const background = c.background ?? fromLab([mode === "dark" ? 0.16 : 0.95, ...(toLab(c.accent).slice(1).map((v) => v * 0.06) as [number, number])]);
  const dark = toLab(background)[0] < 0.6;
  const text = c.text ?? fromLab([dark ? 0.95 : 0.19, ...(toLab(background).slice(1).map((v) => v * 0.8) as [number, number])]);
  const second = c.second ?? atLight(c.accent, Math.max(0.35, toLab(c.accent)[0] - 0.2));
  const [singer1, singer2, singer3] = singers(c.accent, background);
  const p = { voice: c.accent, inst: mix(c.accent, dark ? "#ffffff" : background, dark ? 0.6 : 0.45), bass: second, drums: text, words: text, singer1, singer2, singer3, ...c, background, text, second };
  return { padVoice: p.voice, padInst: p.inst, padBass: p.bass, padDrums: p.drums, ...p };
}

/** The same theme for the other mode: its hues, as light or dark as that one needs. */
function twin(c: Chosen, mode: Mode): Chosen {
  const own = complete(c, mode === "dark" ? "light" : "dark");
  const background = atLight(own.background, mode === "dark" ? 0.16 : 0.95);
  const fit = (hex: string, enough: number) => readable(hex, background, enough);
  // The 3D controller looks the same in both.
  const { padVoice, padInst, padBass, padDrums } = c;
  const pads = Object.fromEntries(Object.entries({ padVoice, padInst, padBass, padDrums }).filter(([, v]) => v));
  return { accent: fit(own.accent, 4.3), second: fit(own.second, 4.3), background, voice: fit(own.voice, 4.3), inst: fit(own.inst, 2.2), bass: fit(own.bass, 3), ...(c.words && { words: fit(c.words, 4.3) }), ...pads };
}

const chosenIn = (t: Theme, mode: Mode): Chosen => t[mode] ?? twin((mode === "dark" ? t.light : t.dark)!, mode);

export const lookOf = (t: Theme, mode: Mode): Palette => complete(chosenIn(t, mode), mode);

/** The words on top of a colour: whichever reads better. */
const inkOn = (hex: string) => (contrast(hex, "#120a0c") >= contrast(hex, "#fff8f8") ? "#120a0c" : "#fff8f8");

/** The shades between the background and the text, as parts of the way there. */
const STEPS = { "surface-2": 0.07, "surface-hover": 0.11, line: 0.13, "line-strong": 0.21, track: 0.15, "text-2": 0.71, "text-3": 0.46 };

/** The page's colours (tokens.css) for a look. */
export function shades(c: Palette): Record<string, string> {
  const { background: bg, text } = c;
  const dark = toLab(bg)[0] < 0.6;
  const out: Record<string, string> = {
    accent: c.accent,
    "on-accent": inkOn(c.accent),
    second: c.second,
    bg,
    "bg-solid": bg,
    // On paper a card is lighter than the page.
    surface: dark ? mix(bg, text, 0.04) : mix(bg, "#ffffff", 0.45),
    text,
    words: c.words,
    "words-2": mix(bg, c.words, STEPS["text-2"]),
    "words-3": mix(bg, c.words, STEPS["text-3"]),
    ok: mix(c.accent, text, 0.3),
    "dot-off": `${text}1f`,
    "singer-1": c.singer1,
    "singer-1-paper": c.singer1,
    "singer-2": c.singer2,
    "singer-3": c.singer3,
    "c-voice": c.voice,
    "c-inst": c.inst,
    "c-bass": c.bass,
    "on-bass": inkOn(c.bass),
    "c-drums": c.drums,
    "pad-voice": c.padVoice,
    "pad-inst": c.padInst,
    "pad-bass": c.padBass,
    "pad-drums": c.padDrums,
    "logo-sun": c.inst,
    // Its song has to stand out from its outline.
    "logo-song": apart(hue(c.accent).h, hue(c.second).h) > 0.9 ? c.second : text,
  };
  for (const [name, part] of Object.entries(STEPS)) out[name] = mix(bg, text, part);
  return out;
}

const KEY = "palmsong.colours";
interface Kept {
  on: string;
  own: Theme[];
  /** From the last cover. */
  cover?: Chosen;
}
let kept: Kept = { on: DEFAULT, own: [] };
let mode = "dark" as Mode;
const listeners = new Set<() => void>();

const coverTheme = (): Theme => ({ id: COVER, name: tx("Cover"), dark: kept.cover ?? CHERRY.dark });
const ready = (): Theme[] => [THEMES[0], coverTheme(), ...THEMES.slice(1)];
const find = (id: string) => [...ready(), ...kept.own].find((t) => t.id === id) ?? THEMES[0];

function load() {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "null") as Kept | null;
    kept = { on: v?.on ?? DEFAULT, own: Array.isArray(v?.own) ? v.own : [], cover: v?.cover };
  } catch {
    /* the default then */
  }
}

let written: string[] = [];

/** Shows the chosen theme in this window. */
function show() {
  const page = document.documentElement;
  const t = find(kept.on);
  written.forEach((k) => page.style.removeProperty(k));
  written = [];
  Object.assign(MUSIC, SCENE);
  if (t.id !== DEFAULT) {
    for (const [k, v] of Object.entries(shades(lookOf(t, mode)))) {
      page.style.setProperty(`--${k}`, v);
      written.push(`--${k}`);
    }
    // Over covers and in the music's own scenes it's always dark.
    const dark = lookOf(t, "dark");
    const stage = atLight(dark.background, Math.min(0.16, toLab(dark.background)[0]));
    page.style.setProperty("--stage", stage);
    page.style.setProperty("--singer-1-over", dark.singer1);
    written.push("--stage", "--singer-1-over");
    if (dark.words !== dark.text) {
      const over = readable(dark.words, stage, 4.5);
      page.style.setProperty("--words-over", fromHex(over)!.join(" "));
      page.style.setProperty("--words-sung", over);
      written.push("--words-over", "--words-sung");
    }
    for (const k of ["voice", "inst", "bass", "drums"] as const) if (dark[k] !== lookOf(THEMES[0], "dark")[k]) MUSIC[k] = readable(dark[k], stage, 3.2);
  }
  // Canvases read the colours again when this changes (theme.ts).
  page.dataset.colours = `${t.id}${JSON.stringify(t[mode] ?? "")}`;
}

function change(next: Partial<Kept>) {
  kept = { ...kept, ...next };
  try {
    localStorage.setItem(KEY, JSON.stringify(kept));
  } catch {
    /* applies in this window only */
  }
  show();
  listeners.forEach((f) => f());
}

/** The look that shows now, and whether it's the dark or the light one. */
export const lookNow = () => ({ look: lookOf(find(kept.on), mode), mode });

/** Shows the theme's dark or light look from now on. */
export function coloursFor(next: Mode) {
  mode = next;
  show();
  listeners.forEach((f) => f());
}

/** Reads the kept theme, and follows changes made in another window. */
export function followColours() {
  load();
  window.addEventListener("storage", (e) => {
    if (e.key !== KEY) return;
    load();
    show();
    listeners.forEach((f) => f());
  });
}

/** Calls back when the colours change; gives what stops it. */
export const onColours = (f: () => void) => {
  listeners.add(f);
  return () => void listeners.delete(f);
};

let snapshot = { kept, mode };

/** The theme that's on, one's own themes, and whether the dark or light look shows. */
export function useColours() {
  const s = useSyncExternalStore(onColours, () => (snapshot.kept === kept && snapshot.mode === mode ? snapshot : (snapshot = { kept, mode })));
  return { theme: find(s.kept.on), ready: ready(), own: s.kept.own, mode: s.mode };
}

export const isOwn = (t: Theme) => !ready().some((x) => x.id === t.id);
export const coverOn = () => kept.on === COVER;

/** The colours of the cover that shows now. */
export function setCoverColours(cover: Chosen) {
  if (JSON.stringify(cover) !== JSON.stringify(kept.cover)) change({ cover });
}

export const chooseTheme = (id: string) => change({ on: id });

/** A copy of a theme to make one's own, shown at once. */
export function newTheme(from: Theme): Theme {
  const names = kept.own.map((t) => t.name);
  let n = 1;
  while (names.includes(n === 1 ? tx("My colours") : `${tx("My colours")} ${n}`)) n++;
  const t: Theme = { ...from, id: `own-${Date.now()}`, name: n === 1 ? tx("My colours") : `${tx("My colours")} ${n}` };
  change({ on: t.id, own: [...kept.own, t] });
  return t;
}

/** Changes the theme that's on. A ready-made one stays as it is: the change goes into a copy. */
function edit(to: (t: Theme) => Theme) {
  const now = find(kept.on);
  const t = isOwn(now) ? now : newTheme(now);
  change({ own: kept.own.map((x) => (x.id === t.id ? to(x) : x)) });
}

/** Gives a part of the look that shows a colour; null works it out from the others again. */
export function setColour(part: Part, hex: string | null) {
  edit((t) => {
    const c: Chosen = { ...chosenIn(t, mode) };
    if (hex) c[part] = hex;
    else if (part !== "accent") delete c[part];
    return { ...t, [mode]: c };
  });
}

/** Keeps only one colour, in both looks, and works out everything else from it. */
export const matchAll = (accent: string) => edit((t) => ({ id: t.id, name: t.name, [mode]: { accent } }) as Theme);

export const renameTheme = (id: string, name: string) => change({ own: kept.own.map((t) => (t.id === id ? { ...t, name } : t)) });

export const deleteTheme = (id: string) => change({ on: kept.on === id ? DEFAULT : kept.on, own: kept.own.filter((t) => t.id !== id) });
