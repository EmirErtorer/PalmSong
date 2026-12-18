// "Add songs" inside a playlist: a sheet with the library, a search, and a
// tick per song; songs already in the list are marked. Adds in one go.
import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { fmtTime } from "../lib/api";
import { addToPlaylist } from "../lib/playlists";
import { useStore } from "../lib/store";
import type { Playlist } from "../lib/types";
import { Cover } from "./Controls";
import { IconCheck, IconX } from "./Icons";
import { useSongSearch } from "../lib/search";
import { LyricHit } from "./LyricHit";

export function AddSongs({ list, onClose }: { list: Playlist; onClose: () => void }) {
  const library = useStore((s) => s.library);
  const [q, setQ] = useState("");
  const [picked, setPicked] = useState<string[]>([]);
  const input = useRef<HTMLInputElement>(null);
  const inList = useMemo(() => new Set(list.entries.map((e) => e.id)), [list]);
  const playable = useMemo(() => library.filter((t) => !t.error), [library]);
  const found = useSongSearch(playable, q, true);
  const shown = found.slice(0, 300);
  const total = found.length;
  useEffect(() => {
    input.current?.focus();
    const esc = (e: KeyboardEvent) => e.key === "Escape" && onClose();
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [onClose]);
  const toggle = (id: string) => setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));
  const add = () => {
    const byId = new Map(library.map((t) => [t.id, t]));
    addToPlaylist(list, picked.map((id) => byId.get(id)!).filter(Boolean));
    onClose();
  };
  return createPortal(
    <div className="sheet-backdrop" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div className="sheet add-songs" role="dialog" aria-label={`Add songs to ${list.name}`}>
        <div className="row" style={{ gap: 10 }}>
          <h2 style={{ marginRight: "auto" }}>Add songs to {list.name}</h2>
          <button className="icon-btn" onClick={onClose} title="Close (Esc)">
            <IconX />
          </button>
        </div>
        <input
          ref={input}
          className="search"
          placeholder="Search title, artist, album"
          value={q}
          onChange={(e) => setQ(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && shown.length === 1 && toggle(shown[0].id)}
        />
        <div className="add-songs-list">
          {shown.map((t) => {
            const on = picked.includes(t.id);
            const there = inList.has(t.id);
            return (
              <button key={t.id} className={`add-song ${on ? "on" : ""}`} onClick={() => toggle(t.id)} aria-pressed={on}>
                <Cover path={t.cover} size={34} radius={6} />
                <span className="add-song-text">
                  <span className="ellipsis" style={{ fontWeight: 560 }}>
                    {t.title}
                  </span>
                  <span className="ellipsis muted">
                    {t.artist ?? "–"}
                    {t.album ? ` · ${t.album}` : ""}
                    {there ? " · already in the list" : ""}
                  </span>
                  {q && <LyricHit t={t} q={q} />}
                </span>
                <span className="muted tabular">{fmtTime(t.duration)}</span>
                <span className={`add-tick ${on ? "on" : ""}`}>{on && <IconCheck />}</span>
              </button>
            );
          })}
          {total > shown.length && <div className="faint" style={{ padding: 10 }}>{total - shown.length} more: search to find them.</div>}
          {!shown.length && <div className="faint" style={{ padding: 10 }}>Nothing matches “{q}”.</div>}
        </div>
        <div className="row" style={{ gap: 8, justifyContent: "flex-end" }}>
          <span className="muted" style={{ marginRight: "auto" }}>
            {picked.length ? `${picked.length} picked` : "Click songs to pick them"}
          </span>
          <button className="btn" onClick={onClose}>
            Cancel
          </button>
          <button className="btn primary" disabled={!picked.length} onClick={add}>
            Add {picked.length || ""} {picked.length === 1 ? "song" : "songs"}
          </button>
        </div>
      </div>
    </div>,
    document.body,
  );
}
