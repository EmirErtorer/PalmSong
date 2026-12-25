// The Window setting on a Mac and on Windows: solid, or frosted, where what's behind the window shows
// through softly. The system blurs it; the page lies over that in the theme's colours, partly see-through (frost.css).
// Kept in this computer's local storage so it applies before the first paint; other windows follow live.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Effect, EffectState, getCurrentWindow } from "@tauri-apps/api/window";
import { useSyncExternalStore } from "react";
import { contrast, fromHex, toHex } from "./colour";
import { lookNow, mix, onColours, readable, shades } from "./colours";
import { onCorners } from "./corners";
import { isMac, isWindows } from "./os";

interface Kept {
  on: boolean;
  /** How see-through the window and its cards are, and how strong the theme's colour is in it: 0 to 1. */
  see: number;
  cards: number;
  tint: number;
}
const KEY = "palmsong.window";
const NORMAL: Kept = { on: false, see: 1, cards: 1, tint: 1 };
/** Can windows be frosted on this system? */
export const canFrost = isMac || isWindows;
/** Did the system ask for solid windows the last time ("Reduce transparency" on a Mac, "Transparency effects" off on Windows)? */
const REDUCE = "palmsong.lessTransparency";

/** How much of the page's own colour covers the blur, from the slider's lowest to its highest. */
const PAGE = { dark: [0.92, 0.28], light: [0.9, 0.24] } as const;
const CARD = [0.85, 0.12] as const;
/** The more see-through the window, the stronger the shade right behind the words: this much at most. */
const SHADE = 0.55;
/** The brightest (dark look) or darkest (light look) the system makes the blur, over a white or black picture. */
const WORST = isMac ? { dark: "#a9a9a9", light: "#767676" } : { dark: "#929292", light: "#878787" };
/** Windows 11 lays this much of a grey over its blur. Older ones don't, so there the page does. */
const VEIL = { dark: "#555555", light: "#d3d3d3", part: 0.64 } as const;
/** Is it a Windows whose blur has no grey of its own? As it was the last time. */
const PLAIN = "palmsong.plainBlur";

let kept = NORMAL;
let reduce = false;
let plain = false;
const listeners = new Set<() => void>();

function load() {
  try {
    kept = { ...NORMAL, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
    reduce = localStorage.getItem(REDUCE) === "1";
    plain = localStorage.getItem(PLAIN) === "1";
  } catch {
    kept = NORMAL;
  }
}

const between = ([a, b]: readonly [number, number], part: number) => a + (b - a) * part;

function keep(key: string, is: boolean) {
  try {
    localStorage.setItem(key, is ? "1" : "0");
  } catch {
    /* only the first paint is affected */
  }
}

/** One colour lying over another, as the screen mixes them. */
function over(top: string, part: number, under: string): string {
  const [a, b] = [fromHex(top)!, fromHex(under)!];
  return toHex([0, 1, 2].map((i) => Math.round(a[i] * part + b[i] * (1 - part))) as [number, number, number]);
}

const seeThrough = (hex: string, part: number) => `rgb(${fromHex(hex)!.join(" ")} / ${part.toFixed(3)})`;

/** Puts the page's colours for the frosted look in place. */
function show() {
  const page = document.documentElement;
  const on = kept.on && !reduce && canFrost;
  if (!on) {
    delete page.dataset.window;
    delete page.dataset.frost;
    return;
  }
  const { look, mode } = lookNow();
  const c = shades(look);
  const tinted = (hex: string) => mix(hex, look.accent, kept.tint * 0.3);
  const base = tinted(c.bg);
  const part = between(PAGE[mode], kept.see);
  // Words are as bright (or dark) as they need to be over the worst that can be behind them.
  const shade = SHADE * Math.min(1, Math.max(0, (0.75 - part) / 0.45));
  // Counted for half: it's thin around small words.
  const behind = over(base, shade / 2, over(base, part, WORST[mode]));
  const words = (hex: string, enough: number) => (contrast(hex, behind) < enough ? readable(hex, behind, enough) : hex);
  const set = (name: string, value: string) => page.style.setProperty(`--frost-${name}`, value);
  if (plain) {
    const covered = part + (1 - part) * VEIL.part;
    set("page", seeThrough(over(base, part / covered, VEIL[mode]), covered));
  } else set("page", seeThrough(base, part));
  set("card", seeThrough(tinted(c.surface), between(CARD, kept.cards)));
  set("float", seeThrough(tinted(c.bg), 0.88));
  set("shade", seeThrough(base, Math.min(1, shade * 1.5)));
  set("text", words(c.text, 7));
  set("text-2", words(c["text-2"], 4.5));
  set("text-3", words(c["text-3"], 3.8));
  // A song's words, and the strips under them.
  set("words", words(c.words, 7));
  set("words-2", words(c["words-2"], 4.5));
  set("words-3", words(c["words-3"], 3));
  set("line", seeThrough(c.text, 0.14));
  for (const k of ["voice", "inst", "bass", "drums"]) set(`c-${k}`, words(c[`c-${k}`], 2.2));
  // Words and small icons in a colour.
  set("accent", words(look.accent, 3.6));
  set("ok", words(c.ok, 3.6));
  set("bad", words("#ff4a4a", 3.6));
  page.dataset.window = "frosted";
  // Canvases read the colours again when this changes (theme.ts).
  page.dataset.frost = `${behind}${base}`;
}

let blurred: string | undefined;

/** Asks the system for the blur. A solid window stays as it starts. */
function blur() {
  if (!canFrost || !("__TAURI_INTERNALS__" in window)) return;
  if (isWindows) return blurOnWindows();
  const win = getCurrentWindow();
  const panel = win.label === "panel";
  const on = kept.on && !reduce;
  const corner = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--corner"));
  const radius = panel ? (on ? corner * 1.4 : 14) : undefined;
  const want = `${on} ${radius}`;
  if (want === blurred || (!on && blurred === undefined)) return;
  blurred = want;
  const effects = on ? [Effect.HudWindow] : [panel ? Effect.Popover : Effect.UnderWindowBackground];
  win.setEffects({ effects, state: on || panel ? EffectState.Active : EffectState.FollowsWindowActiveState, radius }).catch(() => {});
}

/** The window itself is see-through on Windows only while it's frosted. */
function blurOnWindows() {
  const on = kept.on && !reduce;
  const want = `${on}`;
  if (want === blurred || (!on && blurred === undefined)) return;
  blurred = want;
  invoke<boolean>("frost_window", { on, dark: lookNow().mode === "dark" }).then((is) => {
    if (is === plain) return;
    plain = is;
    keep(PLAIN, is);
    show();
  }, () => {});
}

function apply() {
  show();
  blur();
  listeners.forEach((f) => f());
}

function reduced(is: boolean) {
  if (is === reduce) return;
  reduce = is;
  keep(REDUCE, is);
  apply();
}

/** Apply the Window setting in this window, and follow changes made in another one and in the system. */
export function followFrost() {
  if (!canFrost) return;
  load();
  apply();
  onColours(show);
  onCorners(blur);
  window.addEventListener("storage", (e) => {
    if (e.key !== KEY) return;
    load();
    apply();
  });
  if (!("__TAURI_INTERNALS__" in window)) return;
  invoke<boolean>("reduce_transparency").then(reduced, () => {});
  listen<boolean>("reduce-transparency", (e) => reduced(e.payload));
}

export function setFrost(next: Partial<Kept>) {
  kept = { ...kept, ...next };
  try {
    localStorage.setItem(KEY, JSON.stringify(kept));
  } catch {
    /* applies in this window only */
  }
  apply();
}

let snapshot = { ...kept, reduce };

/** The Window setting, and whether the system asks for less transparency. */
export function useFrost() {
  return useSyncExternalStore(
    (f) => {
      listeners.add(f);
      return () => void listeners.delete(f);
    },
    () => (snapshot.on === kept.on && snapshot.see === kept.see && snapshot.cards === kept.cards && snapshot.tint === kept.tint && snapshot.reduce === reduce ? snapshot : (snapshot = { ...kept, reduce })),
  );
}
