// Size and fonts of the text. Kept in this computer's local storage so they apply before the first
// paint; other windows follow live.
import { getCurrentWindow, LogicalSize } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { useSyncExternalStore } from "react";
import { tx } from "../i18n";

/** Where a font is used, and the page's variable for it (tokens.css). */
export const PLACES = [
  { value: "app", label: tx("App"), css: "--font", what: tx("Buttons, lists and settings") },
  { value: "titles", label: tx("Titles"), css: "--font-display", what: tx("The names of pages and big numbers") },
  { value: "lyrics", label: tx("Lyrics"), css: "--font-lyrics", what: tx("The words of a song") },
  { value: "labels", label: tx("Labels"), css: "--mono", what: tx("Small capitals, times and numbers") },
] as const;
export type Place = (typeof PLACES)[number]["value"];

interface Kept {
  size: number;
  lyrics: number;
  fonts: Partial<Record<Place, string>>;
}

const KEY = "palmsong.text";
const NORMAL: Kept = { size: 1, lyrics: 1, fonts: {} };
/** The smallest window everything fits in, at the normal size (tauri.conf.json). */
const LEAST = { w: 1000, h: 700 };

let kept = NORMAL;
const listeners = new Set<() => void>();

function load() {
  try {
    kept = { ...NORMAL, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    kept = NORMAL;
  }
}

/** The sizes this screen has room for. */
export const SIZES = [
  { value: 0.9, label: tx("Small") },
  { value: 1, label: tx("Normal") },
  { value: 1.1, label: tx("Large") },
  { value: 1.2, label: tx("Extra large") },
].filter((s) => s.value <= 1 || (LEAST.w * s.value <= window.screen.availWidth && LEAST.h * s.value <= window.screen.availHeight));

let zoomed = 1;
/** Everything grows together, and the smallest window with it, so nothing ever runs out of room. */
async function zoom(size: number) {
  if (size === zoomed || !("__TAURI_INTERNALS__" in window)) return;
  const win = getCurrentWindow();
  // The menu-bar panel has one size.
  if (win.label !== "main") return;
  zoomed = size;
  const w = LEAST.w * size;
  const h = LEAST.h * size;
  await win.setMinSize(new LogicalSize(w, h));
  const now = (await win.innerSize()).toLogical(await win.scaleFactor());
  if (now.width < w || now.height < h) await win.setSize(new LogicalSize(Math.max(w, now.width), Math.max(h, now.height)));
  await getCurrentWebview().setZoom(size);
}

function show() {
  const page = document.documentElement;
  for (const p of PLACES) {
    const font = kept.fonts[p.value];
    if (font) page.style.setProperty(p.css, font);
    else page.style.removeProperty(p.css);
  }
  page.style.setProperty("--lyrics-size", String(kept.lyrics));
  // Canvases read the fonts again when this changes (theme.ts).
  page.dataset.fonts = JSON.stringify(kept.fonts);
  zoom(Math.min(kept.size, SIZES[SIZES.length - 1].value)).catch(() => {});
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

/** Applies the text settings in this window, and follows changes made in another one. */
export function followText() {
  load();
  show();
  window.addEventListener("storage", (e) => {
    if (e.key !== KEY) return;
    load();
    show();
    listeners.forEach((f) => f());
  });
}

const subscribe = (f: () => void) => {
  listeners.add(f);
  return () => void listeners.delete(f);
};
export const useText = () => useSyncExternalStore(subscribe, () => kept);

export const setSize = (size: number) => change({ size });
export const setLyricsSize = (lyrics: number) => change({ lyrics });
export const setFont = (place: Place, font: string | null) => change({ fonts: { ...kept.fonts, [place]: font ?? undefined } });

let pen: CanvasRenderingContext2D | null = null;
/** Whether this computer has a font: a missing one draws exactly like what stands in for it. */
export function hasFont(name: string): boolean {
  pen ??= document.createElement("canvas").getContext("2d")!;
  const width = (font: string) => {
    pen!.font = `40px ${font}`;
    return pen!.measureText("mmwWill1.0Qg@").width;
  };
  return ["monospace", "serif"].some((other) => width(`${css(name)}, ${other}`) !== width(other));
}

/** A font's name as the page writes it. */
export const css = (name: string) => (/^(ui-|system-ui)/.test(name) ? name : `"${name.replace(/["\\]/g, "")}"`);

/** Fonts worth offering, of which only those on this computer are shown. The ones made to be easy to read come first. */
export const FONTS = [
  { name: "Atkinson Hyperlegible" },
  { name: "OpenDyslexic" },
  { name: "Lexend" },
  { name: "Verdana" },
  { name: "ui-rounded", label: tx("Rounded") },
  { name: "ui-serif", label: "New York" },
  { name: "Avenir Next" },
  { name: "Helvetica Neue" },
  { name: "Segoe UI" },
  { name: "Ubuntu" },
  { name: "Trebuchet MS" },
  { name: "Georgia" },
  { name: "Palatino" },
  { name: "Cambria" },
  { name: "Futura" },
  { name: "Optima" },
  { name: "American Typewriter" },
  { name: "Comic Sans MS" },
  { name: "Menlo" },
  { name: "Consolas" },
  { name: "DejaVu Sans Mono" },
] as { name: string; label?: string }[];
