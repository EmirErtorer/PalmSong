// Smart playlists: what each rule means, the songs that fit, their order, and ideas to start from.
import { distanceFrom } from "./alike";
import { driveOf, factsNow, type Facts } from "./facts";
import { isFav, playsOf, splitArtists } from "./music";
import type { Smart, SmartRule, Track } from "./types";
import { tx, txc } from "../i18n";

/** Songs with these are known from the parts Song mode splits a song into. */
export const HANDS = ["bass", "voice", "drums", "shape", "feel"] as const;
export type Hand = (typeof HANDS)[number];

/** The levels of each, from little to much. */
export const LEVELS: Record<Hand, readonly string[]> = {
  bass: ["light", "medium", "strong"],
  voice: ["none", "some", "lots"],
  drums: ["few", "some", "busy"],
  shape: ["even", "moves", "builds"],
  feel: ["calm", "steady", "driving"],
};

const DAY = 86_400_000;
const pick = (v: number, low: number, high: number, names: readonly string[]) => names[v < low ? 0 : v < high ? 1 : 2];

/** The levels a song may have: one, two when its voice is only known from its words, or null when
 *  the song hasn't been prepared. The steps are where a library of 224 prepared songs of all kinds
 *  falls into parts that feel different. */
export function levelsOf(f: Facts | undefined, what: Hand): readonly string[] | null {
  const names = LEVELS[what];
  if (what === "feel") {
    const d = driveOf(f);
    return d == null ? null : [pick(d, 0.4, 0.75, names)];
  }
  if (!f) return null;
  if (what === "voice") {
    if (f.singing == null) return f.words ? ["some", "lots"] : null;
    return [f.singing < 0.12 && f.words ? "some" : pick(f.singing, 0.12, 0.6, names)];
  }
  if (what === "bass") return f.bass == null ? null : [pick(f.bass, 0.15, 0.25, names)];
  if (what === "drums") return f.drums == null ? null : [pick(f.drums, 1, 3.3, names)];
  return f.swing == null ? null : [pick(f.swing, 3.5, 7, names)];
}

/** The genres in a song's tag: "Musical, Soundtrack" is two, "R&B/Soul" one. */
export const genresOf = (t: Track) =>
  (t.genre ?? "")
    .split(/\s*[;,]\s*/)
    .map((g) => g.trim())
    .filter(Boolean);

const LOSSLESS = /^(flac|alac|wav|pcm|aiff?|ape|wv)/i;
export function formatsOf(t: Track): string[] {
  if (!t.codec) return [];
  if (!LOSSLESS.test(t.codec)) return ["compressed"];
  return (t.bits ?? 16) > 16 || (t.sample_rate ?? 0) > 48_000 ? ["lossless", "hires"] : ["lossless"];
}

/** The number a rule with a lowest and a highest is about. */
export function numberOf(on: string, t: Track, f: Facts | undefined): number | null {
  if (on === "year") return t.year ?? null;
  if (on === "length") return t.duration == null ? null : t.duration / 60;
  if (on === "tempo") return f?.tempo == null ? null : Math.round(f.tempo);
  if (on === "plays") return playsOf(t.id)?.n ?? 0;
  return null;
}

/** Says of a song whether a rule is true, or null when that isn't known yet. */
type Test = (t: Track, i: number) => boolean | null;

function testOf(r: SmartRule, library: Track[], prepared: Record<string, true>): Test {
  const facts = factsNow();
  const any = new Set((r.any ?? []).map((x) => x.toLowerCase()));
  const text = r.text?.trim().toLowerCase() ?? "";
  const has = (s: string | null | undefined) => !!s && s.toLowerCase().includes(text);
  const one = (values: string[]) => values.some((v) => any.has(v.toLowerCase()));
  switch (r.on) {
    case "text":
      return (t) => has([t.title, t.artist, t.album].filter(Boolean).join(" "));
    case "title":
      return (t) => has(t.title);
    case "album":
      return (t) => has(t.album);
    case "words":
      return (t) => (facts[t.path] ? has(facts[t.path].words) : null);
    case "artist":
      return (t) => (text ? has(t.artist) || has(t.album_artist) : false) || (any.size > 0 && one([...splitArtists(t.artist ?? ""), t.album_artist ?? ""]));
    case "genre":
      return (t) => one(genresOf(t));
    case "format":
      return (t) => one(formatsOf(t));
    case "lang":
      return (t) => (facts[t.path]?.lang ? one([facts[t.path].lang!]) : null);
    case "year":
    case "length":
    case "tempo":
    case "plays":
      return (t) => {
        const v = numberOf(r.on, t, facts[t.path]);
        return v == null ? null : v >= (r.min ?? -Infinity) && v <= (r.max ?? Infinity);
      };
    case "fav":
      return (t) => isFav(t.id);
    case "ready":
      return (t) => !!prepared[t.path];
    case "lyrics":
      return (t) => (facts[t.path] ? !!facts[t.path].words : null);
    case "translated":
      return (t) => (facts[t.path] ? facts[t.path].translations.length > 0 : null);
    case "played": {
      const since = Date.now() - (r.max ?? 30) * DAY;
      return (t) => (playsOf(t.id)?.last ?? 0) >= since;
    }
    case "added":
      return (_, i) => i >= library.length - (r.max ?? 25);
    case "like": {
      const seed = library.find((t) => t.id === r.any?.[0]);
      if (!seed) return () => false;
      const far = distanceFrom(seed);
      return (t) => {
        if (t.id === seed.id) return true;
        const d = far(t);
        return d == null ? null : d <= (r.max ?? CLOSE.near);
      };
    }
    case "bass":
    case "voice":
    case "drums":
    case "shape":
    case "feel": {
      const on = r.on as Hand;
      return (t) => {
        const levels = levelsOf(facts[t.path], on);
        if (!levels) return null;
        const fits = levels.filter((l) => any.has(l)).length;
        return fits === levels.length ? true : fits ? null : false;
      };
    }
    default:
      // From a PalmSong that knows more kinds: it changes nothing here.
      return () => true;
  }
}

/** How far songs may be from one they should feel like. */
export const CLOSE = { near: 0.7, around: 0.95, far: 1.25 };

/** A rule that's still being written, such as one with no genre picked, asks for nothing. */
export function isWhole(r: SmartRule) {
  if (["text", "title", "album", "words"].includes(r.on)) return !!r.text?.trim();
  if (r.on === "artist") return !!r.text?.trim() || !!r.any?.length;
  if (["genre", "format", "lang", "like", ...HANDS].includes(r.on)) return !!r.any?.length;
  if (["year", "length", "tempo", "plays"].includes(r.on)) return r.min != null || r.max != null;
  return true;
}

/** The songs that fit, and those that might, once PalmSong has prepared them. */
export function fitting(s: Smart, library: Track[], prepared: Record<string, true>) {
  const tests = s.rules.filter(isWhole).map((r) => {
    const test = testOf(r, library, prepared);
    return (t: Track, i: number) => {
      const is = test(t, i);
      return is == null || !r.not ? is : !is;
    };
  });
  const yes: Track[] = [];
  const maybe: Track[] = [];
  library.forEach((t, i) => {
    if (t.error) return;
    let sure = 0;
    let no = 0;
    for (const test of tests) {
      const is = test(t, i);
      if (is) sure++;
      else if (is === false) no++;
      // Settled before the slower rules.
      if (s.either ? is : is === false) break;
    }
    if (!tests.length || (s.either ? sure : sure === tests.length)) yes.push(t);
    else if ((s.either || !no) && no < tests.length && !prepared[t.path]) maybe.push(t);
  });
  return { yes, maybe };
}

/** A number for a song that's another one each day. */
function mixed(id: string, day: number) {
  let h = 2166136261 ^ day;
  for (let i = 0; i < id.length; i++) h = Math.imul(h ^ id.charCodeAt(i), 16777619);
  h = Math.imul(h ^ (h >>> 15), 2246822507);
  return (h ^ (h >>> 13)) >>> 0;
}

function ordered(songs: Track[], s: Smart, library: Track[]): Track[] {
  const facts = factsNow();
  const by = (of: (t: Track) => number | null | undefined, down = false) => {
    const v = new Map(songs.map((t) => [t.id, of(t)]));
    // Songs it isn't known for come last either way.
    return [...songs].sort((a, b) => {
      const [x, y] = [v.get(a.id), v.get(b.id)];
      if (x == null || y == null) return x == null ? (y == null ? 0 : 1) : -1;
      return down ? y - x : x - y;
    });
  };
  const names = (of: (t: Track) => string | null) => [...songs].sort((a, b) => (of(a) ?? "\uffff").localeCompare(of(b) ?? "\uffff"));
  switch (s.order) {
    case "newest":
      return [...songs].reverse();
    case "title":
      return names((t) => t.title);
    case "artist":
      return names((t) => t.artist);
    case "yearDown":
      return by((t) => t.year, true);
    case "yearUp":
      return by((t) => t.year);
    case "tempoUp":
      return by((t) => facts[t.path]?.tempo);
    case "tempoDown":
      return by((t) => facts[t.path]?.tempo, true);
    case "calmFirst":
      return by((t) => driveOf(facts[t.path]));
    case "most":
      return by((t) => playsOf(t.id)?.n ?? 0, true);
    case "least":
      return by((t) => playsOf(t.id)?.n ?? 0);
    case "longAgo":
      return by((t) => playsOf(t.id)?.last ?? 0);
    case "mixed": {
      const now = new Date();
      const day = Math.floor((now.getTime() - now.getTimezoneOffset() * 60_000) / DAY);
      return by((t) => mixed(t.id, day));
    }
    case "closest": {
      const id = s.rules.find((r) => r.on === "like")?.any?.[0];
      const seed = library.find((t) => t.id === id);
      if (!seed) return songs;
      const far = distanceFrom(seed);
      return by((t) => (t.id === id ? -1 : far(t)));
    }
    default:
      return songs;
  }
}

/** The songs of a smart list, in its order and no more than it takes. */
export function smartSongs(s: Smart, library: Track[], prepared: Record<string, true>): Track[] {
  return cut(ordered(fitting(s, library, prepared).yes, s, library), s);
}

/** The same with these songs in it as well, wherever its order puts them. They don't count for its length. */
export function smartSongsWith(ids: Set<string>, s: Smart, library: Track[], prepared: Record<string, true>): Track[] {
  const fit = new Set(smartSongs(s, library, prepared));
  return ordered(library.filter((t) => fit.has(t) || ids.has(t.id)), s, library);
}

function cut(songs: Track[], s: Smart): Track[] {
  if (!s.limit) return songs;
  if (!s.limit.minutes) return songs.slice(0, s.limit.n);
  let left = s.limit.n * 60;
  return songs.filter((t) => {
    const d = t.duration ?? 0;
    if (d > left) return false;
    left -= d;
    return true;
  });
}

export interface Idea {
  id: string;
  name: string;
  about: string;
  smart: Smart;
}

/** Lists to start from. Only ones that find something are shown. */
export function ideas(library: Track[]): Idea[] {
  const any = (on: string, ...of: string[]): SmartRule => ({ on, any: of });
  // The ten years most of the songs are from.
  const decades = new Map<number, number>();
  for (const t of library) if (t.year) decades.set(Math.floor(t.year / 10) * 10, (decades.get(Math.floor(t.year / 10) * 10) ?? 0) + 1);
  const from = [...decades].sort((a, b) => b[1] - a[1])[0]?.[0];
  const list: Idea[] = [
    { id: "bass", name: tx("Strong left hand"), about: tx("The songs with the most bass."), smart: { rules: [any("bass", "strong")], order: "mixed" } },
    { id: "builds", name: tx("Big build-ups"), about: tx("Quiet at first, then everything at once."), smart: { rules: [any("shape", "builds")], order: "mixed" } },
    { id: "loved", name: tx("Forgotten favourites"), about: tx("Songs with a heart, not played for a month."), smart: { rules: [{ on: "fav" }, { on: "played", not: true, max: 30 }], order: "longAgo" } },
    { id: "calm", name: tx("Calm hands"), about: tx("An hour of gentle songs with few drums."), smart: { rules: [any("feel", "calm"), any("drums", "few")], order: "mixed", limit: { n: 60, minutes: true } } },
    { id: "drums", name: tx("Drum workout"), about: tx("45 minutes of fast songs, full of drums."), smart: { rules: [any("drums", "busy"), { on: "tempo", min: 120 }], order: "tempoUp", limit: { n: 45, minutes: true } } },
    { id: "voice", name: tx("All about the voice"), about: tx("Lots of singing, hardly any drums."), smart: { rules: [any("voice", "lots"), any("drums", "few")], order: "mixed" } },
    { id: "follow", name: tx("Songs to read along"), about: tx("Lots of singing, with lyrics to follow."), smart: { rules: [{ on: "lyrics" }, any("voice", "lots")], order: "mixed" } },
    { id: "never", name: tx("Never played"), about: tx("25 songs you haven't tried, new ones each day."), smart: { rules: [{ on: "plays", max: 0 }], order: "mixed", limit: { n: 25 } } },
  ];
  if (from) list.push({ id: "years", name: `${from}–${from + 9}`, about: tx("The years most of your songs are from."), smart: { rules: [{ on: "year", min: from, max: from + 9 }], order: "yearUp" } });
  return list;
}

/** The name of a level. */
export function levelName(what: Hand, level: string): string {
  const names: Record<string, string> = {
    "bass light": txc("bass", "light"),
    "bass medium": txc("bass", "medium"),
    "bass strong": txc("bass", "strong"),
    "voice none": txc("singing in a song", "none"),
    "voice some": txc("singing in a song", "some"),
    "voice lots": txc("singing in a song", "lots"),
    "drums few": txc("drums in a song", "few"),
    "drums some": txc("drums in a song", "some"),
    "drums busy": txc("drums in a song", "busy"),
    "shape even": txc("a whole song", "even"),
    "shape moves": txc("a whole song", "changes"),
    "shape builds": txc("a whole song", "builds up"),
    "feel calm": tx("calm"),
    "feel steady": tx("steady"),
    "feel driving": tx("driving"),
  };
  return names[`${what} ${level}`] ?? level;
}
