// What a music player keeps beyond the files: favourites and plays (on this computer, in local
// storage), and the library as albums and artists.
import { useSyncExternalStore } from "react";
import { api } from "./api";
import { getState, subscribe } from "./store";
import type { Track } from "./types";
import { tx } from "../i18n";

const FAV_KEY = "palmsong.favourites";
const PLAYS_KEY = "palmsong.plays";
/** When they were last changed. */
const AT_KEY = "palmsong.musicAt";

type Plays = Record<string, { n: number; last: number }>;

function read<T>(key: string, empty: T): T {
  try {
    return JSON.parse(localStorage.getItem(key) ?? "") as T;
  } catch {
    return empty;
  }
}

let favs = new Set<string>(read<string[]>(FAV_KEY, []));
let plays: Plays = read<Plays>(PLAYS_KEY, {});
let version = 0;
const listeners = new Set<() => void>();
// The app shuffles, so it's told the favourites.
const tellLiked = () => void api.setLiked([...favs]).catch(() => {});
tellLiked();
const changed = () => {
  version++;
  listeners.forEach((l) => l());
};
const watch = (cb: () => void) => {
  listeners.add(cb);
  return () => listeners.delete(cb);
};

// Another window (the menu bar panel) may change them too.
window.addEventListener("storage", (e) => {
  if (e.key === FAV_KEY) favs = new Set(read<string[]>(FAV_KEY, []));
  else if (e.key === PLAYS_KEY) plays = read<Plays>(PLAYS_KEY, {});
  else return;
  changed();
});

/** Keeps them here and in the app's data, where nothing clears them. */
function keep(at = Date.now()) {
  const favourites = [...favs];
  localStorage.setItem(FAV_KEY, JSON.stringify(favourites));
  localStorage.setItem(PLAYS_KEY, JSON.stringify(plays));
  localStorage.setItem(AT_KEY, String(at));
  return { at, favourites, plays };
}
const save = () => void api.musicKeep(keep()).catch(() => {});

/** At the start: the newer of what this window has and what's in the app's data. */
export async function matchMusic() {
  const kept = await api.musicKept();
  const at = Number(localStorage.getItem(AT_KEY));
  if (kept && kept.at > at) {
    favs = new Set(kept.favourites);
    plays = kept.plays;
    keep(kept.at);
    tellLiked();
    changed();
  } else if ((!kept || kept.at < at) && (favs.size || Object.keys(plays).length)) save();
}

/** Re-renders when favourites or plays change. */
export function useMusic() {
  useSyncExternalStore(watch, () => version);
  return { isFav, plays };
}

export const isFav = (id: string) => favs.has(id);

export function setFav(ids: string[], on: boolean) {
  for (const id of ids) on ? favs.add(id) : favs.delete(id);
  save();
  tellLiked();
  changed();
}

/** Favourites and plays of copies that leave go to the ones that stay. */
export function mergeSongs(pairs: [gone: string, kept: string][]) {
  const next = { ...plays };
  for (const [gone, kept] of pairs) {
    if (favs.delete(gone)) favs.add(kept);
    const p = next[gone];
    if (!p) continue;
    delete next[gone];
    next[kept] = { n: p.n + (next[kept]?.n ?? 0), last: Math.max(p.last, next[kept]?.last ?? 0) };
  }
  plays = next;
  setFav([], true);
}

export const favourites = (library: Track[]) => library.filter((t) => favs.has(t.id) && !t.error);

/** Played songs, the latest first. */
export const recentlyPlayed = (library: Track[], max = 50) =>
  library
    .filter((t) => plays[t.id] && !t.error)
    .sort((a, b) => plays[b.id].last - plays[a.id].last)
    .slice(0, max);

/** The songs played most, most first. */
export const mostPlayed = (library: Track[], max = 50) =>
  library
    .filter((t) => plays[t.id] && !t.error)
    .sort((a, b) => plays[b.id].n - plays[a.id].n || plays[b.id].last - plays[a.id].last)
    .slice(0, max);

const playCount = (id: string) => plays[id]?.n ?? 0;

/** How often a song was played, and when last (ms), if it was. */
export const playsOf = (id: string) => plays[id];

/** Counts a play once a song has played for 30 seconds (or half of a
 * shorter one). Playing it again from the start counts again. */
export function startPlayCounting() {
  let id: string | null = null;
  let counted = false;
  let lastPos = 0;
  return subscribe(() => {
    const p = getState().player;
    const t = p?.listening ? null : p?.track;
    if (!t) return;
    if (t.id !== id || p!.position < lastPos - 5) {
      id = t.id;
      counted = false;
    }
    lastPos = p!.position;
    const need = Math.min(30, (t.duration ?? 60) / 2);
    if (!counted && p!.state === "playing" && p!.position >= need) {
      counted = true;
      const was = plays[t.id];
      plays = { ...plays, [t.id]: { n: (was?.n ?? 0) + 1, last: Date.now() } };
      save();
      changed();
    }
  });
}

// ---- albums and artists --------------------------------------------------

export interface Album {
  key: string;
  title: string;
  artist: string;
  year: number | null;
  cover: string | null;
  songs: Track[];
}

/** Who an album is by: its album artist, else the artist most of its songs have. */
const albumArtist = (t: Track) => t.album_artist ?? t.artist ?? tx("Unknown artist");

/** The genres in a song's tag: "Musical, Soundtrack" is two, "R&B/Soul" one. */
export function genresOf(t: { genre?: string | null }): string[] {
  const seen = new Map<string, string>();
  for (const g of (t.genre ?? "").split(/[;,\0]/).map((g) => g.trim())) if (g && !seen.has(g.toLowerCase())) seen.set(g.toLowerCase(), g);
  return [...seen.values()];
}

/** The people in an artist tag: "Tom Odell, AURORA" and "A; B" are two,
 *  while "Tyler, The Creator" and "Captain & Tennille" stay one. */
export function splitArtists(tag: string): string[] {
  const names = tag
    .split(/\s*;\s*|,\s+(?!the\s)/i)
    .map((n) => n.trim())
    .filter(Boolean);
  return names.length ? names : [tag];
}

/** Everyone a song is by: its artists, else its album artist. */
const artistNames = (t: Track) => splitArtists(t.artist ?? t.album_artist ?? tx("Unknown artist"));

/** Whether `name` is among the song's artists or its album's. */
export function byArtist(t: Track, name: string) {
  const k = name.toLowerCase();
  const has = (tag?: string | null) => !!tag && splitArtists(tag).some((n) => n.toLowerCase() === k);
  return has(t.artist ?? tx("Unknown artist")) || has(t.album_artist);
}

const plain = (s: string) => s.normalize("NFKD").toLowerCase().replace(/[^\p{L}\p{N}]+/gu, " ").trim();

/** The same for copies of one song, whatever file or album they're in. */
export const sameSong = (t: Track) => `${plain(t.title)}\u0000${plain(artistNames(t)[0])}`;

export const albumKey = (t: Track) => `${(t.album ?? "").toLowerCase()}\u0000${albumArtist(t).toLowerCase()}`;

/** Songs in album order: disc, then track number, then title. */
function albumOrder(a: Track, b: Track) {
  return (
    (a.disc_number ?? 1) - (b.disc_number ?? 1) ||
    (a.track_number ?? 999) - (b.track_number ?? 999) ||
    a.title.localeCompare(b.title, undefined, { sensitivity: "base" })
  );
}

const byName = (a: string, b: string) => a.localeCompare(b, undefined, { sensitivity: "base", numeric: true });

export function albumsOf(library: Track[]): Album[] {
  const map = new Map<string, Album>();
  for (const t of library) {
    if (!t.album || t.error) continue;
    const k = albumKey(t);
    let a = map.get(k);
    if (!a) {
      a = { key: k, title: t.album, artist: albumArtist(t), year: t.year ?? null, cover: t.cover, songs: [] };
      map.set(k, a);
    }
    a.songs.push(t);
    a.cover ??= t.cover;
    a.year ??= t.year ?? null;
  }
  const out = [...map.values()];
  out.forEach((a) => a.songs.sort(albumOrder));
  return out.sort((a, b) => byName(a.title, b.title));
}

export interface Artist {
  name: string;
  songs: Track[];
  albums: number;
  cover: string | null;
}

export function artistsOf(library: Track[]): Artist[] {
  const map = new Map<string, Artist & { albumSet: Set<string> }>();
  for (const t of library) {
    if (t.error) continue;
    for (const name of artistNames(t)) {
      const k = name.toLowerCase();
      let a = map.get(k);
      if (!a) {
        a = { name, songs: [], albums: 0, cover: null, albumSet: new Set() };
        map.set(k, a);
      }
      a.songs.push(t);
      if (t.album) a.albumSet.add(t.album.toLowerCase());
      a.cover ??= t.cover;
    }
  }
  return [...map.values()]
    .map(({ albumSet, ...a }) => ({ ...a, albums: albumSet.size }))
    .sort((a, b) => byName(a.name, b.name));
}

// ---- sorting ---------------------------------------------------------------

export type SortKey = "added" | "title" | "artist" | "album" | "year" | "time" | "plays";
export type Sort = { key: SortKey; desc: boolean };

/** Sort a list; "added" keeps the library's order (newest last), and an
 * album sort keeps each album in track order. */
export function sortSongs<T extends { t: Track }>(rows: T[], s: Sort): T[] {
  if (s.key === "added" && !s.desc) return rows;
  if (s.key === "added") return [...rows].reverse();
  const text = (x?: string | null) => x ?? "";
  const cmp = (a: Track, b: Track): number => {
    switch (s.key) {
      case "title":
        return byName(a.title, b.title);
      case "artist":
        return byName(text(a.artist), text(b.artist)) || byName(text(a.album), text(b.album)) || albumOrder(a, b);
      case "album":
        return byName(text(a.album), text(b.album)) || albumOrder(a, b);
      case "year":
        return (a.year ?? 0) - (b.year ?? 0) || byName(text(a.album), text(b.album)) || albumOrder(a, b);
      case "time":
        return (a.duration ?? 0) - (b.duration ?? 0);
      case "plays":
        return playCount(a.id) - playCount(b.id);
      default:
        return 0;
    }
  };
  const out = [...rows].sort((x, y) => cmp(x.t, y.t));
  return s.desc ? out.reverse() : out;
}

/** "3 h 12 min", "42 min". */
export function totalTime(songs: Track[]) {
  const s = songs.reduce((n, t) => n + (t.duration ?? 0), 0);
  const h = Math.floor(s / 3600);
  const m = Math.round((s % 3600) / 60);
  return h ? tx("{h} h {m} min", { h, m }) : tx("{m} min", { m });
}
