// The open playlist's header (cover, name, actions) and the smart rule.
import { useEffect, useMemo, useRef, useState } from "react";
import type { Feel, Playlist, SmartRule, TempoBand, Track } from "../lib/types";
import { playAll, playShuffled, useStore } from "../lib/store";
import { asksMusic, deletePlaylist, exportM3u, isBuiltIn, renamePlaylist, setRule, tempoOf } from "../lib/playlists";
import { energyOf, langName, useFacts } from "../lib/facts";
import { totalTime } from "../lib/music";
import { useDismiss } from "./Controls";
import { IconPlay, IconPlus, IconShuffle } from "./Icons";
import { AddSongs } from "./AddSongs";
import { ListReady, PrepareButton } from "./Prepare";
import { CoverChooser, PlaylistArt } from "./PlaylistCover";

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
      <MusicRule r={{ ...r, text }} set={set} />
    </div>
  );
}

/** The part of a smart rule about the music itself and its words. */
function MusicRule({ r, set }: { r: SmartRule; set: (x: Partial<SmartRule>) => void }) {
  const facts = useFacts();
  const library = useStore((s) => s.library);
  // The languages sung in the library, the most common first.
  const { langs, known } = useMemo(() => {
    const count = new Map<string, number>();
    let known = 0;
    for (const t of library) {
      const f = facts[t.path];
      if (f?.lang) count.set(f.lang, (count.get(f.lang) ?? 0) + 1);
      if (energyOf(t.path) != null || tempoOf(f)) known++;
    }
    return { langs: [...count].sort((a, b) => b[1] - a[1]), known };
  }, [facts, library]);
  const pick = <T extends string>(v: string): T | null => (v ? (v as T) : null);
  return (
    <div className="pl-rule-music">
      <span className="muted">Music that feels</span>
      <select value={r.feel ?? ""} onChange={(e) => set({ feel: pick<Feel>(e.target.value) })} aria-label="Feel">
        <option value="">any way</option>
        <option value="calm">calm</option>
        <option value="steady">steady</option>
        <option value="driving">driving</option>
      </select>
      <span className="muted">at</span>
      <select value={r.tempo ?? ""} onChange={(e) => set({ tempo: pick<TempoBand>(e.target.value) })} aria-label="Tempo">
        <option value="">any tempo</option>
        <option value="slow">slow tempo, under 90 BPM</option>
        <option value="medium">medium tempo, 90–120</option>
        <option value="fast">fast tempo, over 120</option>
      </select>
      <select value={r.voice ?? ""} onChange={(e) => set({ voice: pick<"sung" | "instrumental">(e.target.value) })} aria-label="Voice">
        <option value="">sung or not</option>
        <option value="sung">sung</option>
        <option value="instrumental">instrumental</option>
      </select>
      <span className="muted">with words in</span>
      <select value={r.lang ?? ""} onChange={(e) => set({ lang: e.target.value || null })} aria-label="Language of the words">
        <option value="">any language</option>
        {langs.map(([code, n]) => (
          <option key={code} value={code}>
            {langName(code)} ({n})
          </option>
        ))}
      </select>
      <label className="pl-check">
        <input type="checkbox" checked={!!r.translated} onChange={(e) => set({ translated: e.target.checked })} /> translated
      </label>
      {asksMusic(r) && (
        <div className="faint pl-rule-note">
          Feel, tempo and voice are known for songs played or prepared in PalmSong: {known.toLocaleString("en-US")} of {library.length.toLocaleString("en-US")} so far. Each one played joins in.
        </div>
      )}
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
  return (
    <div className="pl-head">
      <div className="pl-head-art">
        <PlaylistArt p={p} songs={songs} size={150} />
        <CoverChooser p={p} songs={songs} />
        <ListReady songs={songs} />
      </div>
      <div className="col" style={{ gap: 10, minWidth: 0, flex: 1 }}>
        <div className="kicker-sm">{fixed ? "Automatic playlist" : p.smart ? "Smart playlist" : "Playlist"}</div>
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
          <button className="btn" disabled={playable.length < 2} onClick={() => playShuffled(playable)}>
            <IconShuffle /> Shuffle
          </button>
          {!p.smart && (
            <button className="btn" onClick={() => setAdding(true)}>
              <IconPlus /> Add songs
            </button>
          )}
          <PrepareButton list={playable} filtered={false} />
          <ExportButton p={p} songs={songs} />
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

/** Save the list for other players, or with its lyrics for someone else. */
function ExportButton({ p, songs }: { p: Playlist; songs: Track[] }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useDismiss(open, () => setOpen(false), [ref]);
  const go = (withWords: boolean) => (setOpen(false), exportM3u(p, songs, withWords));
  return (
    <div className="menu-wrap" ref={ref}>
      <button className="btn" disabled={!songs.length} aria-expanded={open} onClick={() => setOpen(!open)}>
        Export
      </button>
      {open && (
        <div className="menu left">
          <button onClick={() => go(false)} title="An .m3u8 file other players on this computer can open">
            Playlist file…
          </button>
          <button onClick={() => go(true)} title="A folder with the list and the lyrics. Someone with the same songs gets both by importing the list.">
            Folder with lyrics…
          </button>
        </div>
      )}
    </div>
  );
}
