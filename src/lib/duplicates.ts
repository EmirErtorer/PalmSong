// Songs that are in the library more than once, and which copy to keep.
import { factsNow } from "./facts";
import { isFav, sameSong } from "./music";
import type { Track } from "./types";

/** Copies of one song, the best first; `extra` can go: the others on the
 *  best one's album. A copy on another album belongs to that album. */
export interface Copies {
  key: string;
  songs: Track[];
  extra: string[];
}

/** Copies may differ by this much in length (s): a longer gap is another
 *  recording. */
const CLOSE = 2;

const LOSSLESS = /flac|alac|pcm|wav|aiff/i;

export function copiesIn(library: Track[], prepared: Record<string, true>): Copies[] {
  const groups = new Map<string, Track[]>();
  for (const t of library) {
    if (t.error) continue;
    const k = sameSong(t);
    const g = groups.get(k);
    if (g) g.push(t);
    else groups.set(k, [t]);
  }
  // How good a copy is: how it sounds first, then what's known about it.
  const facts = factsNow();
  const worth = (t: Track) =>
    (LOSSLESS.test(t.codec ?? "") ? 1e6 + (t.bits ?? 16) * 1e4 + (t.sample_rate ?? 0) / 100 : 0) +
    (prepared[t.path] ? 40 : 0) +
    (isFav(t.id) ? 20 : 0) +
    (facts[t.path]?.words ? 10 : 0) +
    (t.edited ? 5 : 0) +
    (t.cover ? 2 : 0);
  const out: Copies[] = [];
  for (const [key, all] of groups) {
    if (all.length < 2) continue;
    all.sort((a, b) => (a.duration ?? 0) - (b.duration ?? 0));
    let run: Track[] = [];
    const flush = () => {
      if (run.length > 1) {
        const songs = [...run].sort((a, b) => worth(b) - worth(a));
        const album = (t: Track) => (t.album ?? "").toLowerCase();
        out.push({ key: `${key}\u0000${songs[0].id}`, songs, extra: songs.slice(1).filter((t) => album(t) === album(songs[0])).map((t) => t.id) });
      }
      run = [];
    };
    for (const t of all) {
      if (run.length && (t.duration ?? 0) - (run[run.length - 1].duration ?? 0) > CLOSE) flush();
      run.push(t);
    }
    flush();
  }
  return out.sort((a, b) => a.songs[0].title.localeCompare(b.songs[0].title));
}
