// What the app remembers about showing lyrics, and where in them a song is.
import { useState } from "react";
import type { Lyrics } from "./types";

// v2: nudges made before lyrics were timed by their words are dropped.
const DELAY_KEY = "palmsong.lyricsDelay2";
// v2: the translation leads for everyone; an older switch came from testing.
const ORIGINAL_KEY = "palmsong.lyricsOriginalFirst2";

/** Each song's own nudge by its path, in seconds. */
function readDelays(): Record<string, number> {
  try {
    return JSON.parse(localStorage.getItem(DELAY_KEY) ?? "{}") ?? {};
  } catch {
    return {};
  }
}

/** How much later this song's words were set to come (s). */
export const delayOf = (path: string) => readDelays()[path] ?? 0;

/** Returns the delay as it's kept: at most 10 s, in hundredths. */
export function saveDelay(path: string, d: number): number {
  const v = Math.round(Math.max(-10, Math.min(10, d)) * 100) / 100;
  const all = readDelays();
  if (v === 0) delete all[path];
  else all[path] = v;
  localStorage.setItem(DELAY_KEY, JSON.stringify(all));
  return v;
}

/** Do the original words lead, with the translation small below them? */
export const originalLeads = () => localStorage.getItem(ORIGINAL_KEY) === "1";

export function useOriginalLeads(): [boolean, () => void] {
  const [on, setOn] = useState(originalLeads);
  const swap = () => {
    localStorage.setItem(ORIGINAL_KEY, on ? "0" : "1");
    setOn(!on);
  };
  return [on, swap];
}

/** The line that's on at `t`: the last one started, held until the next. */
export function lineAt(l: Lyrics, t: number): number {
  let i = -1;
  for (let k = 0; k < l.lines.length; k++) {
    if (l.lines[k].start - 0.15 <= t) i = k;
    else break;
  }
  // A line stays up through the pause after it, but not for ever.
  if (i >= 0 && t > l.lines[i].end + 4 && (l.lines[i + 1]?.start ?? Infinity) - t > 1.5) return -1;
  return i;
}
