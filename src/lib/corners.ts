// The Corners setting: how round every corner is, and whether pills stay round. Kept in this
// computer's local storage so it applies before the first paint; other windows follow live.
import { useEffect, useState } from "react";

export type Corners = { size: number; pills: boolean };

const KEY = "palmsong.corners";
export const DEFAULT_CORNERS: Corners = { size: 10, pills: true };

function load(): Corners {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? "null");
    if (v && typeof v.size === "number" && typeof v.pills === "boolean") return v;
  } catch {
    /* the default then */
  }
  return DEFAULT_CORNERS;
}

function apply(c: Corners) {
  const root = document.documentElement;
  root.style.setProperty("--corner", `${c.size}px`);
  if (c.pills) delete root.dataset.pills;
  else root.dataset.pills = "off";
}

/** Apply the Corners setting in this window, and follow changes made in another one. */
export function followCorners() {
  apply(load());
  window.addEventListener("storage", (e) => {
    if (e.key === KEY) apply(load());
  });
}

/** The Corners setting and a setter that saves and applies it. */
export function useCorners(): [Corners, (c: Corners) => void] {
  const [corners, setCorners] = useState(load);
  useEffect(() => apply(corners), [corners]);
  const save = (c: Corners) => {
    try {
      localStorage.setItem(KEY, JSON.stringify(c));
    } catch {
      /* applies in this window only */
    }
    setCorners(c);
  };
  return [corners, save];
}
