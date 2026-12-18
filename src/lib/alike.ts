// Songs that feel like a song: close in drive and tempo, sung or not like it,
// in the same language. Only what PalmSong has heard can be compared, so it
// grows as songs are played and prepared.
import { energyOf, factsNow } from "./facts";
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

/** Up to `n` songs that feel like `seed`, the closest first, no more than
 * three by one artist so that it doesn't turn into the album. */
export function alike(seed: Track, library: Track[], n = 25): Track[] {
  const facts = factsNow();
  const e0 = energyOf(seed.path);
  if (e0 == null) return [];
  const f0 = facts[seed.path];
  const v0 = voiceOf(f0);
  const scored: [number, Track][] = [];
  for (const t of library) {
    if (t.error || t.id === seed.id || t.path === seed.path) continue;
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
    if (d < 1.2) scored.push([d, t]);
  }
  scored.sort((a, b) => a[0] - b[0]);
  const per = new Map<string, number>();
  // Copies of one song (another file, another album) count once.
  const same = (t: Track) => `${t.title.toLowerCase()}\u0000${(t.artist ?? "").toLowerCase()}`;
  const seen = new Set([same(seed)]);
  const out: Track[] = [];
  for (const [, t] of scored) {
    if (seen.has(same(t))) continue;
    seen.add(same(t));
    const who = (t.artist ?? "").toLowerCase();
    const k = per.get(who) ?? 0;
    if (who && k >= 3) continue;
    per.set(who, k + 1);
    out.push(t);
    if (out.length >= n) break;
  }
  return out;
}
