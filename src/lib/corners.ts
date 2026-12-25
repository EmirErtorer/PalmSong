// The Corners setting: how round every corner is. Kept in this computer's local storage so it
// applies before the first paint; other windows follow live.
import { useEffect, useState } from "react";
import { tx } from "../i18n";

const KEY = "palmsong.corners";
export const CORNERS = [
  { value: "4", label: tx("Sharp") },
  { value: "10", label: tx("Soft") },
  { value: "14", label: tx("Round") },
  { value: "20", label: tx("Extra round") },
];
const DEFAULT = "14";

const listeners = new Set<() => void>();

/** Calls back when the corners change. */
export const onCorners = (f: () => void) => void listeners.add(f);

function load(): string {
  try {
    const v = localStorage.getItem(KEY);
    if (CORNERS.some((c) => c.value === v)) return v!;
  } catch {
    /* the default then */
  }
  return DEFAULT;
}

function apply(size: string) {
  document.documentElement.style.setProperty("--corner", `${size}px`);
  listeners.forEach((f) => f());
}

/** Apply the Corners setting in this window, and follow changes made in another one. */
export function followCorners() {
  apply(load());
  window.addEventListener("storage", (e) => {
    if (e.key === KEY) apply(load());
  });
}

/** The Corners setting and a setter that saves and applies it. */
export function useCorners(): [string, (size: string) => void] {
  const [corners, setCorners] = useState(load);
  useEffect(() => apply(corners), [corners]);
  const save = (size: string) => {
    try {
      localStorage.setItem(KEY, size);
    } catch {
      /* applies in this window only */
    }
    setCorners(size);
  };
  return [corners, save];
}
