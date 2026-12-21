// Dark or light, by the Appearance setting (System follows the computer live). The page gets data-theme,
// the native window the same appearance. The last choice is cached, so the first paint before
// settings arrive is right.
import { getCurrentWindow } from "@tauri-apps/api/window";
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

function apply(next: ThemeChoice) {
  const changed = next !== choice;
  if (!changed) return;
  choice = next;
  document.documentElement.dataset.theme = shownTheme();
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

/** Start following the Appearance setting in this window. */
export function followTheme() {
  choice = cached();
  document.documentElement.dataset.theme = shownTheme();
  if ("__TAURI_INTERNALS__" in window) getCurrentWindow().setTheme(choice === "system" ? null : choice).catch(() => {});
  darkQuery.addEventListener("change", () => {
    if (choice === "system") {
      document.documentElement.dataset.theme = shownTheme();
      // Let colour readers (the 3D stage) pick up the new palette.
      setState({});
    }
  });
  subscribe(() => {
    const t = getState().settings?.theme;
    if (t) apply(t);
  });
}

const colours = new Map<string, string>();
let coloursOf: string | undefined;

/** A colour of the theme shown, for canvases. Asking the page for it every frame is slow. */
export function themeColour(name: string): string {
  const theme = document.documentElement.dataset.theme;
  if (theme !== coloursOf) {
    colours.clear();
    coloursOf = theme;
  }
  let c = colours.get(name);
  if (!c) {
    c = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
    if (c) colours.set(name, c);
  }
  return c;
}
