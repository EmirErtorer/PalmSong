// Playlists in the library: the shelf of lists, the open list's header,
// and the menu that adds songs to a list.
import { useEffect, useRef, useState, type ReactNode } from "react";
import type { Playlist, SmartRule, Track } from "../lib/types";
import { useStore } from "../lib/store";
import { BUILT_IN, addToPlaylist, createPlaylist, createSmart, deletePlaylist, exportM3u, importM3u, isBuiltIn, renamePlaylist, setRule } from "../lib/playlists";
import { IconList, IconPlus, IconSpark } from "./Icons";

/** A small menu under a button; closes on a click elsewhere or Escape. */
function Menu({ button, children, align = "left" }: { button: (open: () => void) => ReactNode; children: (close: () => void) => ReactNode; align?: "left" | "right" }) {
  const [on, setOn] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!on) return;
    const away = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setOn(false);
    const esc = (e: KeyboardEvent) => e.key === "Escape" && setOn(false);
    document.addEventListener("mousedown", away);
    document.addEventListener("keydown", esc);
    return () => {
      document.removeEventListener("mousedown", away);
      document.removeEventListener("keydown", esc);
    };
  }, [on]);
  return (
    <div className="menu-wrap" ref={ref} onClick={(e) => e.stopPropagation()}>
      {button(() => setOn(!on))}
      {on && <div className={`menu ${align}`}>{children(() => setOn(false))}</div>}
    </div>
  );
}

export function PlaylistShelf({ selected, onSelect }: { selected: string | null; onSelect: (id: string | null) => void }) {
  const lists = useStore((s) => s.playlists);
  const chip = (id: string | null, name: string, smart: boolean) => (
    <button key={id ?? "all"} className={`pl-chip ${selected === id ? "on" : ""}`} onClick={() => onSelect(id)} title={name}>
      {smart && <IconSpark />}
      <span className="ellipsis">{name}</span>
    </button>
  );
  return (
    <div className="pl-shelf">
      {chip(null, "All songs", false)}
      {BUILT_IN.map((p) => chip(p.id, p.name, true))}
      {lists.length > 0 && <span className="pl-sep" />}
      {lists.map((p) => chip(p.id, p.name, !!p.smart))}
      <Menu
        button={(open) => (
          <button className="pl-chip pl-new" onClick={open} title="New playlist">
            <IconPlus /> New
          </button>
        )}
      >
        {(close) => (
          <>
            <button onClick={() => (close(), onSelect(createPlaylist().id))}>
              <IconList /> Playlist
            </button>
            <button onClick={() => (close(), onSelect(createSmart().id))}>
              <IconSpark /> Smart playlist
            </button>
            <button onClick={async () => (close(), onSelect((await importM3u()) ?? selected))}>
              <IconPlus /> Import .m3u
            </button>
          </>
        )}
      </Menu>
    </div>
  );
}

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

/** Name, actions and (for smart lists) the rule of the open list. */
export function PlaylistHead({ p, songs, onGone }: { p: Playlist; songs: Track[]; onGone: () => void }) {
  const fixed = isBuiltIn(p);
  const [name, setName] = useState(p.name);
  useEffect(() => setName(p.name), [p.name]);
  const missing = songs.filter((t) => t.error).length;
  const [sure, setSure] = useState(false);
  useEffect(() => setSure(false), [p.id]);
  return (
    <div className="col" style={{ gap: 10 }}>
      <div className="row" style={{ gap: 10, alignItems: "baseline" }}>
        {fixed ? (
          <h1>{p.name}</h1>
        ) : (
          <input
            className="pl-name"
            value={name}
            aria-label="Playlist name"
            onChange={(e) => setName(e.target.value)}
            onBlur={() => (name.trim() ? renamePlaylist(p, name) : setName(p.name))}
            onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
          />
        )}
      </div>
      <div className="row" style={{ gap: 8 }}>
        <span className="muted" style={{ marginRight: "auto" }}>
          {songs.length} {songs.length === 1 ? "song" : "songs"}
          {missing > 0 && ` · ${missing} not found`}
          {p.smart ? " · fills itself" : songs.length > 1 ? " · drag to reorder" : ""}
        </span>
        <button className="btn small" disabled={!songs.length} onClick={() => exportM3u(p, songs)} title="Save as an .m3u8 file other players can open">
          Export
        </button>
        {!fixed &&
          (sure ? (
            <button className="btn small danger" onClick={() => (deletePlaylist(p), onGone())}>
              Delete {p.name}?
            </button>
          ) : (
            <button className="btn small" onClick={() => setSure(true)} title="Delete this playlist (the songs stay in the library)">
              Delete
            </button>
          ))}
      </div>
      {p.smart && !fixed && <RuleEditor p={p} />}
    </div>
  );
}

/** The row button that adds a song (or several) to a list. */
export function AddToPlaylist({ tracks, onPick }: { tracks: Track[]; onPick?: (id: string) => void }) {
  const lists = useStore((s) => s.playlists).filter((p) => !p.smart);
  return (
    <Menu
      align="right"
      button={(open) => (
        <button className="icon-btn song-action" title="Add to a playlist" onClick={open}>
          <IconList />
        </button>
      )}
    >
      {(close) => (
        <>
          <div className="menu-label">Add to</div>
          {lists.map((p) => (
            <button key={p.id} onClick={() => (close(), addToPlaylist(p, tracks))}>
              <span className="ellipsis">{p.name}</span>
            </button>
          ))}
          <button onClick={() => (close(), onPick?.(createPlaylist(tracks).id))}>
            <IconPlus /> New playlist
          </button>
        </>
      )}
    </Menu>
  );
}
