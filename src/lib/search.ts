// Song search. Each song's text is folded once (lowercase, no accents,
// Turkish ı/İ as i, no punctuation) and kept until the song changes, so a
// keystroke only scans ready strings. Every typed word must be found; the
// best matches come first when asked. Only if nothing matches exactly, one
// wrong, missing, extra or swapped letter is allowed in words of 5+ letters.
// Songs are also found by their words: the typed words as a phrase in the
// lyrics (see lyricsOf). A title, artist or album match ranks above a
// lyrics match unless the phrase is three words or more.
import type { Track } from "./types";
import { useMemo } from "react";
import { factsNow, onFacts, useFacts, type FactsMap } from "./facts";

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

// ------------------------------------------------------------ lyrics

type Words = { lines: string[]; folded: string[]; joined: string; starts: number[] };
let wordsOf: Map<string, Words> = new Map();
let wordsFrom: FactsMap | null = null;

/** A song's words, folded once per change of the facts. */
function lyricsOf(path: string): Words | null {
  const facts = factsNow();
  if (facts !== wordsFrom) {
    wordsFrom = facts;
    wordsOf = new Map();
  }
  let w = wordsOf.get(path);
  if (w === undefined) {
    const text = facts[path]?.words;
    if (!text) return null;
    const lines = text.split("\n");
    const folded = lines.map(fold);
    const starts: number[] = [];
    let at = 0;
    for (const f of folded) {
      starts.push(at);
      at += f.length + 1;
    }
    w = { lines, folded, joined: ` ${folded.join(" ")} `, starts };
    wordsOf.set(path, w);
  }
  return w;
}

// Fold all the words in a quiet moment once they arrive, so the first
// search doesn't wait for it. Starts with the first page that searches.
let warming = false;
function warm() {
  if (warming) return;
  warming = true;
  onFacts(() => {
    const idle = window.requestIdleCallback ?? ((f: () => void, _o?: unknown) => setTimeout(f, 200));
    idle(() => Object.keys(factsNow()).forEach(lyricsOf), { timeout: 3000 });
  });
}

/** Whether a query is worth looking for in lyrics: a single short word is
 * in half of all songs. */
const lyricsQuery = (whole: string) => whole.includes(" ") || whole.length >= 6;

function lyricsScore(t: Track, whole: string, words: number): number {
  const w = lyricsOf(t.path);
  if (!w || !w.joined.includes(` ${whole} `)) return 0;
  return words >= 3 ? 4 * words : 1 + words;
}

/** The line of a song's lyrics where the query is found (by its words, as
 * shown), split around the match; null when its lyrics don't have it. */
export function lyricHit(t: Track, q: string): { before: string; hit: string; after: string } | null {
  const whole = fold(q);
  if (!whole || !lyricsQuery(whole)) return null;
  const w = lyricsOf(t.path);
  if (!w) return null;
  const at = w.joined.indexOf(` ${whole} `);
  if (at < 0) return null;
  // The line the match starts on (a phrase may run into the next one).
  let i = 0;
  while (i + 1 < w.starts.length && w.starts[i + 1] <= at) i++;
  const line = w.lines[i];
  // The match in the line as written: from each word on, fold word by word
  // until the query is spelled out (or the line ends partway into it).
  const parts = line.split(/(\s+)/);
  for (let s = 0; s < parts.length; s++) {
    if (!parts[s].trim()) continue;
    let acc = "";
    for (let e = s; e < parts.length; e++) {
      const f = fold(parts[e]);
      if (!f) continue;
      acc = acc ? `${acc} ${f}` : f;
      const done = acc === whole || acc.startsWith(`${whole} `);
      if (done || (e === parts.length - 1 && whole.startsWith(`${acc} `))) {
        return { before: parts.slice(0, s).join(""), hit: parts.slice(s, e + 1).join(""), after: parts.slice(e + 1).join("") };
      }
      if (!whole.startsWith(`${acc} `)) break;
    }
  }
  return { before: "", hit: line, after: "" };
}

/** How many songs have words to search. */
export const songsWithWords = () => Object.values(factsNow()).filter((f) => f.words).length;

function score(k: Key, words: string[], whole: string, fuzzy: boolean, t?: Track): number {
  const sung = t && !fuzzy && lyricsQuery(whole) ? lyricsScore(t, whole, words.length) : 0;
  let total = 0;
  for (const w of words) {
    const s = wordScore(k, w, fuzzy);
    if (!s) return sung;
    total += s;
  }
  // The whole query at the start of the title, or as the whole title, wins.
  if (k.title === ` ${whole}`) total += 30;
  else if (k.title.startsWith(` ${whole}`)) total += 15;
  return Math.max(total, sung);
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
      const t = song(x);
      const s = score(keyOf(t), words, whole, fuzzy, t);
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

/** searchSongs for a page: again when the list, the query or the songs'
 * words change. */
export function useSongSearch(songs: Track[], q: string, rank = false): Track[] {
  const facts = useFacts();
  warm();
  // eslint-disable-next-line react-hooks/exhaustive-deps
  return useMemo(() => searchSongs(songs, q, rank), [songs, q, rank, facts]);
}

/** Plain text (an album or artist name) holding every typed word, accents ignored. */
export function textMatches(text: string, q: string): boolean {
  const words = fold(q).split(" ").filter(Boolean);
  if (!words.length) return true;
  const f = ` ${fold(text)}`;
  return words.every((w) => f.includes(w));
}
