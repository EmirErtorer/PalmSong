// The song that feels most like another: close in drive and tempo, sung or not like it, in the same
// language. Only songs PalmSong has heard can be compared.
import { energyOf, factsNow, voiceOf } from "./facts";
import { genresOf, sameSong } from "./music";
import type { Track } from "./types";

/** How far apart two tempos are, 0 (same) to 1, a half or double counting
 * as the same beat felt differently. */
function tempoGap(a: number, b: number) {
  const d = Math.abs(Math.log2(a / b)) % 1;
  return Math.min(1, Math.min(d, 1 - d) / 0.2);
}

/** Whether a song is known well enough to find others like it. */
export function canFindAlike(t: Track) {
  factsNow();
  return energyOf(t.path) != null;
}

/** How far songs are from `seed` in how they feel: 0 is the same, above 1 has little in common. Null
 *  for one that isn't known well enough. */
export function distanceFrom(seed: Track): (t: Track) => number | null {
  const facts = factsNow();
  const e0 = energyOf(seed.path);
  const f0 = facts[seed.path];
  const v0 = voiceOf(f0);
  const genres = new Set(genresOf(seed).map((g) => g.toLowerCase()));
  // What each hand gets, where both songs are prepared.
  const hand = (a: number | null | undefined, b: number | null | undefined, whole: number) => (a == null || b == null ? 0 : Math.min(1, Math.abs(a - b) / whole));
  return (t) => {
    const e = energyOf(t.path);
    if (e0 == null || e == null) return null;
    const f = facts[t.path];
    let d = 1.6 * Math.abs(e - e0);
    if (f0?.tempo && f?.tempo) d += 0.8 * tempoGap(f0.tempo, f.tempo);
    else d += 0.3;
    d += 0.4 * hand(f0?.bass, f?.bass, 0.3) + 0.3 * hand(f0?.singing, f?.singing, 0.5) + 0.2 * hand(f0?.swing, f?.swing, 10);
    const v = voiceOf(f);
    if (v0 && v && v !== v0) d += 0.5;
    if (v0 === "sung" && f0?.lang && f?.lang && f.lang !== f0.lang) d += 0.3;
    const others = genres.size ? genresOf(t) : [];
    // One in common is enough.
    if (others.length && !others.some((g) => genres.has(g.toLowerCase()))) d += 0.2;
    return d;
  };
}

/** The song that feels most like `seed`, if any comes close. Copies of it don't count, nor does
 * `playing`, which is on already. */
export function closest(seed: Track, library: Track[], playing?: string): Track | null {
  const far = distanceFrom(seed);
  const itself = sameSong(seed);
  let best: Track | null = null;
  let least = 1.4;
  for (const t of library) {
    if (t.error || t.id === seed.id || t.path === seed.path || t.id === playing) continue;
    const d = far(t);
    if (d != null && d < least && sameSong(t) !== itself) {
      best = t;
      least = d;
    }
  }
  return best;
}
