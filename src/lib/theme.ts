// Dark or light, by the Appearance setting (System follows the computer live). The page gets data-theme,
// the native window the same appearance. The last choice is cached, so the first paint before
// settings arrive is right.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { coloursFor, followColours } from "./colours";
import { getState, setState, subscribe } from "./store";
import type { ThemeChoice } from "./types";

const KEY = "palmsong.theme";
const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
let choice: ThemeChoice = "dark";

function cached(): ThemeChoice {
  try {
    const v = localStorage.getItem(KEY);
    return v === "light" || v === "system" ? v : "dark";
  } catch {
    return "dark";
  }
}

/** The theme actually shown for the current choice. */
function shownTheme(): "light" | "dark" {
  return choice === "system" ? (darkQuery.matches ? "dark" : "light") : choice;
}

/** Shows it on the page, in the chosen colours. */
function show() {
  const theme = shownTheme();
  document.documentElement.dataset.theme = theme;
  coloursFor(theme);
}

function apply(next: ThemeChoice) {
  const changed = next !== choice;
  if (!changed) return;
  choice = next;
  show();
  try {
    localStorage.setItem(KEY, next);
  } catch {
    /* only the first paint is affected */
  }
  if ("__TAURI_INTERNALS__" in window) {
    getCurrentWindow()
      .setTheme(next === "system" ? null : next)
      .catch(() => {});
  }
}

/** Start following the Appearance setting and the colours in this window. */
export function followTheme() {
  followColours();
  choice = cached();
  show();
  if ("__TAURI_INTERNALS__" in window) getCurrentWindow().setTheme(choice === "system" ? null : choice).catch(() => {});
  darkQuery.addEventListener("change", () => {
    if (choice === "system") {
      show();
      // Let colour readers (the 3D stage) pick up the new palette.
      setState({});
    }
  });
  subscribe(() => {
    const t = getState().settings?.theme;
    if (t) apply(t);
  });
}

/** Changes whenever the page's colours or fonts do. */
export const coloursNow = () => `${document.documentElement.dataset.theme} ${document.documentElement.dataset.colours} ${document.documentElement.dataset.fonts} ${document.documentElement.dataset.frost}`;

const colours = new Map<string, string>();
let coloursOf: string | undefined;

/** A colour of the theme shown, for canvases. Asking the page for it every frame is slow. */
export function themeColour(name: string): string {
  const now = coloursNow();
  if (now !== coloursOf) {
    colours.clear();
    coloursOf = now;
  }
  let c = colours.get(name);
  if (!c) {
    c = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
    if (c) colours.set(name, c);
  }
  return c;
}
