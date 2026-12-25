// Under an empty, focused search field: what search can find, shown with
// real examples from this library. Clicking one searches for it.
import { useMemo } from "react";
import { fold, songsWithWords } from "../lib/search";
import { useFacts } from "../lib/facts";
import { genresOf } from "../lib/music";
import type { Track } from "../lib/types";
import { IconSearch } from "./Icons";
import { tx, txn } from "../i18n";

type Example = { kind: string; q: string; finds: string };

const pick = <T,>(xs: T[], seed: number): T | undefined => xs[Math.abs(seed) % Math.max(1, xs.length)];

/** Two letters in the middle swapped: a typo search still finds. */
function typo(word: string): string {
  const i = Math.floor(word.length / 2);
  return word.slice(0, i - 1) + word[i] + word[i - 1] + word.slice(i + 1);
}

function examples(library: Track[], words: Record<string, string | null | undefined>, seed: number): Example[] {
  const out: Example[] = [];
  const songs = library.filter((t) => !t.error);
  // A line of the words, a few words from its middle.
  const sung = songs.filter((t) => words[t.path]);
  for (let tries = 0; tries < 12 && sung.length; tries++) {
    const t = pick(sung, seed + tries * 7)!;
    const lines = words[t.path]!.split("\n").filter((l) => {
      const n = l.trim().split(/\s+/).length;
      return n >= 4 && n <= 9 && !/[([]/.test(l);
    });
    const line = pick(lines, seed + tries);
    if (!line) continue;
    const w = line.trim().split(/\s+/);
    const from = w.length > 4 ? 1 : 0;
    const q = w
      .slice(from, from + 3)
      .join(" ")
      .replace(/[.,!?;:"]+/g, "")
      .toLowerCase();
    out.push({ kind: tx("A line of lyrics"), q, finds: `${t.title}${t.artist ? ` · ${t.artist}` : ""}` });
    break;
  }
  // An artist, spelled a little wrong.
  const artists = [...new Set(songs.map((t) => t.artist).filter((a): a is string => !!a && /^[\p{L} ]{6,24}$/u.test(a)))];
  const artist = pick(artists, seed * 3);
  if (artist) {
    const longest = artist.split(" ").sort((a, b) => b.length - a.length)[0];
    if (longest.length >= 5) out.push({ kind: tx("Spelled a bit wrong"), q: typo(fold(longest)), finds: artist });
  }
  // A title with accents, typed without them.
  const accented = songs.filter((t) => fold(t.title) !== t.title.toLowerCase().replace(/[^\p{L}\p{N} ]/gu, "").trim() && /[^\x00-\x7F]/.test(t.title));
  const a = pick(accented, seed * 5);
  if (a) out.push({ kind: tx("Without accents"), q: fold(a.title), finds: a.title });
  // A year or a genre.
  const genres = [...new Set(songs.flatMap(genresOf).filter((g) => g.length <= 16))];
  const years = [...new Set(songs.map((t) => t.year).filter((y): y is number => !!y))];
  const g = seed % 2 ? pick(genres, seed) : undefined;
  const y = pick(years, seed);
  if (g) out.push({ kind: tx("A genre or a year"), q: g.toLowerCase(), finds: txn(songs.filter((t) => genresOf(t).includes(g)).length, "{n} song", "{n} songs") });
  else if (y) out.push({ kind: tx("A genre or a year"), q: String(y), finds: txn(songs.filter((t) => t.year === y).length, "{n} song", "{n} songs") });
  return out;
}

export function SearchShowcase({ library, onPick }: { library: Track[]; onPick: (q: string) => void }) {
  const facts = useFacts();
  // New examples each time the field is focused (this mounts then).
  const seed = useMemo(() => Math.floor(Math.random() * 1e6), []);
  const words = useMemo(() => Object.fromEntries(Object.entries(facts).map(([p, f]) => [p, f.words])), [facts]);
  const list = useMemo(() => examples(library, words, seed), [library, words, seed]);
  const known = useMemo(() => songsWithWords(), [facts]);
  if (!list.length) return null;
  return (
    <div className="search-showcase" role="listbox" aria-label={tx("Things to search for")} onMouseDown={(e) => e.preventDefault()}>
      <div className="search-showcase-head">{tx("Search tips")}</div>
      {list.map((x) => (
        <button key={x.kind} className="search-example" role="option" onClick={() => onPick(x.q)}>
          <span className="search-example-kind">{x.kind}</span>
          <span className="search-example-q">
            <IconSearch /> {x.kind === "A line of lyrics" ? `“${x.q}”` : x.q}
          </span>
          <span className="search-example-finds ellipsis">{tx("finds {finds}", { finds: x.finds })}</span>
        </button>
      ))}
      <div className="search-showcase-foot">
        {known > 0
          ? txn(known, "The words of {n} song are searched too, from its lyrics.", "The words of {n} songs are searched too, from their lyrics.")
          : tx("Songs with lyrics are found by their words too.")}
      </div>
    </div>
  );
}
