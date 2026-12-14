// The open playlist's header (cover, name, actions) and the smart rule.
import { useEffect, useState } from "react";
import type { Playlist, SmartRule, Track } from "../lib/types";
import { playAll, playTrack } from "../lib/store";
import { deletePlaylist, exportM3u, isBuiltIn, renamePlaylist, setRule } from "../lib/playlists";
import { totalTime } from "../lib/music";
import { IconPlay, IconPlus, IconShuffle } from "./Icons";
import { AddSongs } from "./AddSongs";
import { Mosaic } from "../views/PlaylistsView";

function RuleEditor({ p }: { p: Playlist }) {
  const r = p.smart!;
  const [text, setText] = useState(r.text);
  useEffect(() => setText(r.text), [p.id]); // eslint-disable-line react-hooks/exhaustive-deps
  // Typing is saved a moment after it stops.
  useEffect(() => {
    if (text === r.text) return;
    const t = window.setTimeout(() => setRule(p, { ...r, text }), 400);
    return () => clearTimeout(t);
  }, [text]); // eslint-disable-line react-hooks/exhaustive-deps
  const set = (x: Partial<SmartRule>) => setRule(p, { ...r, text, ...x });
  return (
    <div className="pl-rule">
      <span className="muted">Songs whose</span>
      <select value={r.field} onChange={(e) => set({ field: e.target.value as SmartRule["field"] })}>
        <option value="any">title, artist or album</option>
        <option value="title">title</option>
        <option value="artist">artist</option>
        <option value="album">album</option>
      </select>
      <span className="muted">has</span>
      <input className="search" placeholder="any text" value={text} onChange={(e) => setText(e.target.value)} />
      <label className="pl-check">
        <input type="checkbox" checked={r.ready} onChange={(e) => set({ ready: e.target.checked })} /> ready for Song mode
      </label>
      <label className="pl-check">
        <input type="checkbox" checked={!!r.recent} onChange={(e) => set({ recent: e.target.checked ? 25 : null })} /> only the
        {r.recent ? (
          <input className="pl-num" type="number" min={1} max={999} value={r.recent} onChange={(e) => set({ recent: Math.max(1, Number(e.target.value) || 1) })} />
        ) : (
          " last"
        )}{" "}
        added
      </label>
    </div>
  );
}

/** Cover, name, actions and (for smart lists) the rule of the open list. */
export function PlaylistHead({ p, songs, onGone, about }: { p: Playlist; songs: Track[]; onGone: () => void; about?: string }) {
  const fixed = isBuiltIn(p);
  const [name, setName] = useState(p.name);
  useEffect(() => setName(p.name), [p.name]);
  const missing = songs.filter((t) => t.error).length;
  const [sure, setSure] = useState(false);
  const [adding, setAdding] = useState(false);
  useEffect(() => setSure(false), [p.id]);
  const playable = songs.filter((t) => !t.error);
  const shuffle = () => {
    const mixed = [...playable].sort(() => Math.random() - 0.5);
    if (mixed.length) playTrack(mixed[0], mixed);
  };
  return (
    <div className="pl-head">
      <Mosaic songs={songs} size={150} />
      <div className="col" style={{ gap: 10, minWidth: 0, flex: 1 }}>
        <div className="kicker-sm">{fixed ? "Kept for you" : p.smart ? "Smart playlist" : "Playlist"}</div>
        {fixed ? (
          <h1>{p.name}</h1>
        ) : (
          <input
            className="pl-name"
            value={name}
            aria-label="Playlist name"
            title="Click to rename"
            onChange={(e) => setName(e.target.value)}
            onBlur={() => (name.trim() ? renamePlaylist(p, name) : setName(p.name))}
            onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
          />
        )}
        <span className="muted">
          {about ? `${about} ` : ""}
          {songs.length} {songs.length === 1 ? "song" : "songs"}
          {songs.length > 0 && ` · ${totalTime(songs)}`}
          {missing > 0 && ` · ${missing} not found`}
          {p.smart && !fixed ? " · fills itself" : !p.smart && songs.length > 1 ? " · drag to reorder" : ""}
        </span>
        <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
          <button className="btn primary" disabled={!playable.length} onClick={() => playAll(playable)}>
            <IconPlay /> Play
          </button>
          <button className="btn" disabled={playable.length < 2} onClick={shuffle}>
            <IconShuffle /> Shuffle
          </button>
          {!p.smart && (
            <button className="btn" onClick={() => setAdding(true)}>
              <IconPlus /> Add songs
            </button>
          )}
          <button className="btn" disabled={!songs.length} onClick={() => exportM3u(p, songs)} title="Save as an .m3u8 file other players can open">
            Export
          </button>
          {!fixed &&
            (sure ? (
              <button className="btn danger" onClick={() => (deletePlaylist(p), onGone())}>
                Delete {p.name}?
              </button>
            ) : (
              <button className="btn ghost" onClick={() => setSure(true)} title="Delete this playlist (the songs stay in the library)">
                Delete
              </button>
            ))}
        </div>
        {p.smart && !fixed && <RuleEditor p={p} />}
      </div>
      {adding && <AddSongs list={p} onClose={() => setAdding(false)} />}
    </div>
  );
}
