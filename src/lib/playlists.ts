// Playlists: lists you make and smart lists that fill themselves. The app
// keeps them on disk; this file turns them into songs and changes them.
import { save, open } from "@tauri-apps/plugin-dialog";
import { api } from "./api";
import { getState, toast } from "./store";
import { favourites, mostPlayed, recentlyPlayed } from "./music";
import { smartSongs } from "./smart";
import type { Playlist, PlaylistEntry, Smart, Track } from "./types";
import { fromRust, tx, txn } from "../i18n";

/** Lists that are always there and can't be changed. */
export const BUILT_IN: Playlist[] = [
  { id: "built:fav", name: tx("Favourites"), entries: [], smart: { rules: [] } },
  { id: "built:played", name: tx("Recently played"), entries: [], smart: { rules: [] } },
  { id: "built:most", name: tx("Most played"), entries: [], smart: { rules: [] } },
  { id: "built:recent", name: tx("Recently added"), entries: [], smart: { rules: [{ on: "added", max: 25 }], order: "newest" } },
  { id: "built:ready", name: tx("Ready for Song mode"), entries: [], smart: { rules: [{ on: "ready" }] } },
];

/** What a built-in list is, in a line. */
export const BUILT_IN_ABOUT: Record<string, string> = {
  "built:fav": tx("Songs you marked with a heart."),
  "built:played": tx("Songs you played recently."),
  "built:most": tx("The songs you play most."),
  "built:recent": tx("The last 25 songs added to the library."),
  "built:ready": tx("Songs prepared for Song mode, lyrics and the Score."),
};
export const isBuiltIn = (p: Playlist) => p.id.startsWith("built:");

const entryOf = (t: Track): PlaylistEntry => ({ id: t.id, path: t.path, title: t.title, artist: t.artist ?? null });

/** The songs of a list as library tracks. A song that's gone comes back as
 *  a stand-in with an error, so it shows greyed out and can't be played. */
export function songsOf(p: Playlist, library: Track[], prepared: Record<string, true>): Track[] {
  if (p.id === "built:fav") return favourites(library);
  if (p.id === "built:played") return recentlyPlayed(library);
  if (p.id === "built:most") return mostPlayed(library);
  if (p.smart) return smartSongs(p.smart, library, prepared);
  const byId = new Map(library.map((t) => [t.id, t]));
  return p.entries.map((e) => {
    const t = byId.get(e.id);
    if (t) return t;
    return {
      id: e.id,
      path: e.path,
      title: e.title,
      artist: e.artist ?? null,
      album: null,
      start: 0,
      duration: null,
      cover: null,
      error: "file not found",
    } as unknown as Track;
  });
}

// The app saves it and sends every list back.
function put(p: Playlist) {
  api.playlistPut(p).catch((e) => toast(fromRust(e), "error"));
}

const newId = () => `pl${Date.now().toString(16)}${Math.random().toString(16).slice(2, 6)}`;

function freeName(base: string) {
  const names = new Set(getState().playlists.map((p) => p.name));
  if (!names.has(base)) return base;
  for (let n = 2; ; n++) if (!names.has(`${base} ${n}`)) return `${base} ${n}`;
}

export function createPlaylist(tracks: Track[] = [], name = tx("New playlist")): Playlist {
  const p: Playlist = { id: newId(), name: freeName(name), entries: tracks.filter((t) => !t.error).map(entryOf), smart: null };
  put(p);
  return p;
}

export function createSmart(name = tx("New smart playlist"), smart: Smart = { rules: [] }): Playlist {
  const p: Playlist = { id: newId(), name: freeName(name), entries: [], smart };
  put(p);
  return p;
}

/** A list's own cover (a copy in the app's cache), or null for the mosaic. */
export const setPlaylistCover = (p: Playlist, cover: string | null) => put({ ...p, cover });

export const renamePlaylist = (p: Playlist, name: string) => name.trim() && name.trim() !== p.name && put({ ...p, name: name.trim() });
export const setSmart = (p: Playlist, smart: Smart, name = p.name) => put({ ...p, name, smart });
export const deletePlaylist = (p: Playlist) => api.playlistDelete(p.id);

export function addToPlaylist(p: Playlist, tracks: Track[]) {
  const add = tracks.filter((t) => !t.error).map(entryOf);
  if (!add.length) return;
  put({ ...p, entries: [...p.entries, ...add] });
  toast(add.length === 1 ? tx("Added {title} to {name}", { title: add[0].title, name: p.name }) : txn(add.length, "Added {n} song to {name}", "Added {n} songs to {name}", { name: p.name }));
}

export function removeIndexes(p: Playlist, indexes: number[]) {
  const drop = new Set(indexes);
  put({ ...p, entries: p.entries.filter((_, i) => !drop.has(i)) });
}

export function moveEntry(p: Playlist, from: number, to: number) {
  if (from === to) return;
  const entries = [...p.entries];
  const [e] = entries.splice(from, 1);
  entries.splice(to > from ? to - 1 : to, 0, e);
  put({ ...p, entries });
}

export async function importM3u(): Promise<string | null> {
  const res = await open({ multiple: false, filters: [{ name: tx("Playlist"), extensions: ["m3u", "m3u8"] }] });
  if (!res || Array.isArray(res)) return null;
  try {
    return await api.playlistImport(res);
  } catch (e) {
    toast(fromRust(e), "error");
    return null;
  }
}

/** Save a list: for this computer's players, or as a folder to pass on, with
 *  the words of its songs beside it. */
export async function exportM3u(p: Playlist, songs: Track[], withWords = false) {
  const name = p.name.replace(/[/\\:*?"<>|]/g, "-");
  const path = await save(withWords ? { defaultPath: name } : { defaultPath: `${name}.m3u8`, filters: [{ name: tx("Playlist"), extensions: ["m3u8", "m3u"] }] });
  if (!path) return;
  const entries = p.smart ? songs.map(entryOf) : p.entries;
  try {
    if (withWords) {
      const n = await api.playlistShare(path, entries);
      toast(txn(n, "Saved {name} with the lyrics of {n} song", "Saved {name} with the lyrics of {n} songs", { name: p.name }));
    } else {
      await api.playlistExport(path, entries);
      toast(tx("Saved {name}", { name: p.name }));
    }
  } catch (e) {
    toast(fromRust(e), "error");
  }
}
