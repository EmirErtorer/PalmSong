// The song that feels most like another: close in drive and tempo, sung or not like it, in the same
// language. Only songs PalmSong has heard can be compared.
import { energyOf, factsNow } from "./facts";
import { sameSong } from "./music";
import { voiceOf } from "./playlists";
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

/** The song that feels most like `seed`, if any comes close. Copies of it don't count, nor does
 * `playing`, which is on already. */
export function closest(seed: Track, library: Track[], playing?: string): Track | null {
  const facts = factsNow();
  const e0 = energyOf(seed.path);
  if (e0 == null) return null;
  const f0 = facts[seed.path];
  const v0 = voiceOf(f0);
  const itself = sameSong(seed);
  let best: Track | null = null;
  let least = 1.2;
  for (const t of library) {
    if (t.error || t.id === seed.id || t.path === seed.path || t.id === playing) continue;
    const e = energyOf(t.path);
    if (e == null) continue;
    const f = facts[t.path];
    let d = 1.6 * Math.abs(e - e0);
    if (f0?.tempo && f?.tempo) d += 0.8 * tempoGap(f0.tempo, f.tempo);
    else d += 0.3;
    const v = voiceOf(f);
    if (v0 && v && v !== v0) d += 0.5;
    if (v0 === "sung" && f0?.lang && f?.lang && f.lang !== f0.lang) d += 0.3;
    if (seed.genre && t.genre && seed.genre.toLowerCase() !== t.genre.toLowerCase()) d += 0.2;
    if (d < least && sameSong(t) !== itself) {
      best = t;
      least = d;
    }
  }
  return best;
}
