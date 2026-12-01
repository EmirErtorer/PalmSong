// Light or dark: the Appearance setting (System, Light, Dark) decides,
// System following macOS live. The page gets data-theme="light" or "dark"
// for the stylesheet, and the native window (its frame and the frosted
// backing) gets the same appearance. The last choice is cached so the
// first paint, before settings arrive, is already right.
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getState, setState, subscribe } from "./store";
import type { ThemeChoice } from "./types";

const KEY = "palmsong.theme";
const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
let choice: ThemeChoice = "system";

function cached(): ThemeChoice {
  try {
    const v = localStorage.getItem(KEY);
    return v === "light" || v === "dark" ? v : "system";
  } catch {
    return "system";
  }
}

/** The theme actually shown for the current choice. */
export function shownTheme(): "light" | "dark" {
  return choice === "system" ? (darkQuery.matches ? "dark" : "light") : choice;
}

function apply(next: ThemeChoice) {
  const changed = next !== choice;
  choice = next;
  document.documentElement.dataset.theme = shownTheme();
  if (!changed) return;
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
