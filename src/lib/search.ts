// Song search. Each song's text is folded once (lowercase, no accents,
// Turkish ı/İ as i, no punctuation) and kept until the song changes, so a
// keystroke only scans ready strings. Every typed word must be found; the
// best matches come first when asked. Only if nothing matches exactly, one
// wrong, missing, extra or swapped letter is allowed in words of 5+ letters.
import type { Track } from "./types";

const SPECIAL: Record<string, string> = { ı: "i", ß: "ss", æ: "ae", œ: "oe", ø: "o", ł: "l", đ: "d", ð: "d", þ: "th" };

/** Lowercase, accents and punctuation removed: "Arıyo", "ARIYO" and "arıyo!" all give "ariyo". */
export function fold(s: string): string {
  return s
    .replace(/[İI]/g, "i")
    .toLowerCase()
    .normalize("NFD")
    .replace(/[̀-ͯ]/g, "")
    .replace(/[ıßæœøłđðþ]/g, (c) => SPECIAL[c])
    .replace(/['’`´]/g, "")
    .replace(/[^\p{L}\p{N}]+/gu, " ")
    .trim();
}

type Key = { title: string; artist: string; album: string; extra: string; all: string; words: string[] };

// Tracks are replaced, never changed in place, when the library updates, so
// an object's key stays right for its life.
const keys = new WeakMap<Track, Key>();

function keyOf(t: Track): Key {
  let k = keys.get(t);
  if (!k) {
    const title = fold(t.title);
    const artist = fold([t.artist, t.album_artist].filter(Boolean).join(" "));
    const album = fold(t.album ?? "");
    const extra = fold([t.genre, t.year].filter(Boolean).join(" "));
    const all = ` ${title} ${artist} ${album} ${extra} `;
    k = { title: ` ${title}`, artist: ` ${artist}`, album: ` ${album}`, extra, all, words: [...new Set(all.split(" ").filter((w) => w.length >= 4))] };
    keys.set(t, k);
  }
  return k;
}

/** At most one letter wrong, missing, extra, or two neighbours swapped. */
function nearly(a: string, b: string): boolean {
  if (Math.abs(a.length - b.length) > 1) return false;
  let i = 0;
  while (i < a.length && i < b.length && a[i] === b[i]) i++;
  if (i === a.length && i === b.length) return true;
  const rest = (x: string, y: string) => x.slice(i + (x.length >= y.length ? 1 : 0)) === y.slice(i + (y.length >= x.length ? 1 : 0));
  if (a.length !== b.length) return rest(a, b);
  return a.slice(i + 1) === b.slice(i + 1) || (a[i] === b[i + 1] && a[i + 1] === b[i] && a.slice(i + 2) === b.slice(i + 2));
}

// How well one typed word fits a song: 0 when it doesn't.
function wordScore(k: Key, w: string, fuzzy: boolean): number {
  const at = (field: string, start: number, inside: number) => (field.includes(` ${w}`) ? start : field.includes(w) ? inside : 0);
  const s = at(k.title, 10, 6) || at(k.artist, 5, 3) || at(k.album, 3, 2) || (k.extra.includes(w) ? 1 : 0);
  if (s || !fuzzy || w.length < 5) return s;
  // A near miss counts for less than any real match.
  return k.words.some((x) => nearly(w, x) || (x.length > w.length && nearly(w, x.slice(0, w.length)))) ? 0.5 : 0;
}

function score(k: Key, words: string[], whole: string, fuzzy: boolean): number {
  let total = 0;
  for (const w of words) {
    const s = wordScore(k, w, fuzzy);
    if (!s) return 0;
    total += s;
  }
  // The whole query at the start of the title, or as the whole title, wins.
  if (k.title === ` ${whole}`) total += 30;
  else if (k.title.startsWith(` ${whole}`)) total += 15;
  return total;
}

/**
 * The items whose song matches the query. `rank` puts the best matches
 * first; otherwise the given order is kept. An empty query returns them all.
 */
export function searchBy<T>(items: T[], q: string, song: (x: T) => Track, rank = false): T[] {
  const whole = fold(q);
  if (!whole) return items;
  const words = whole.split(" ");
  for (const fuzzy of [false, true]) {
    const hits: { x: T; s: number; i: number }[] = [];
    items.forEach((x, i) => {
      const s = score(keyOf(song(x)), words, whole, fuzzy);
      if (s) hits.push({ x, s, i });
    });
    if (hits.length) {
      if (rank) hits.sort((a, b) => b.s - a.s || a.i - b.i);
      return hits.map((h) => h.x);
    }
  }
  return [];
}

export const searchSongs = (songs: Track[], q: string, rank = false) => searchBy(songs, q, (t) => t, rank);

/** Plain text (an album or artist name) holding every typed word, accents ignored. */
export function textMatches(text: string, q: string): boolean {
  const words = fold(q).split(" ").filter(Boolean);
  if (!words.length) return true;
  const f = ` ${fold(text)}`;
  return words.every((w) => f.includes(w));
}
