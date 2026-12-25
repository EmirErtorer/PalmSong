// "Add songs" inside a playlist: a sheet with the library, a search, and a
// tick per song; songs already in the list are marked. Adds in one go.
import { useEffect, useMemo, useRef, useState } from "react";
import { fmtTime } from "../lib/api";
import { addToPlaylist } from "../lib/playlists";
import { useStore } from "../lib/store";
import type { Playlist, Track } from "../lib/types";
import { Cover } from "./Controls";
import { IconCheck } from "./Icons";
import { Sheet } from "./Sheet";
import { useSongSearch } from "../lib/search";
import { LyricHit } from "./LyricHit";
import { tx, txn } from "../i18n";

export function AddSongs({ list, songs, onClose }: { list: Playlist; songs: Track[]; onClose: () => void }) {
  const library = useStore((s) => s.library);
  const [q, setQ] = useState("");
  const [picked, setPicked] = useState<string[]>([]);
  const input = useRef<HTMLInputElement>(null);
  const inList = useMemo(() => new Set(songs.map((t) => t.id)), [songs]);
  const playable = useMemo(() => library.filter((t) => !t.error), [library]);
  const found = useSongSearch(playable, q, true);
  const shown = found.slice(0, 300);
  const total = found.length;
  useEffect(() => {
    input.current?.focus();
  }, []);
  const toggle = (id: string) => setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));
  const add = () => {
    const byId = new Map(library.map((t) => [t.id, t]));
    addToPlaylist(list, picked.map((id) => byId.get(id)!).filter(Boolean));
    onClose();
  };
  return (
    <Sheet title={tx("Add songs to {name}", { name: list.name })} className="add-songs" onClose={onClose}>
      <input
        ref={input}
        className="search"
        placeholder={tx("Search title, artist, album")}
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
              <Cover path={t.cover} size={34} />
              <span className="add-song-text">
                <span dir="auto" className="ellipsis" style={{ fontWeight: 560 }}>
                  {t.title}
                </span>
                <span dir="auto" className="ellipsis muted">
                  {t.artist ?? "–"}
                  {t.album ? ` · ${t.album}` : ""}
                  {there ? " · " + tx("already in the list") : ""}
                </span>
                {q && <LyricHit t={t} q={q} />}
              </span>
              <span className="muted tabular">{fmtTime(t.duration)}</span>
              <span className={`add-tick ${on ? "on" : ""}`}>{on && <IconCheck />}</span>
            </button>
          );
        })}
        {total > shown.length && <div className="faint" style={{ padding: 10 }}>{txn(total - shown.length, "{n} more: search to find it.", "{n} more: search to find them.")}</div>}
        {!shown.length && <div className="faint" style={{ padding: 10 }}>{tx("Nothing matches “{q}”.", { q })}</div>}
      </div>
      <div className="row" style={{ gap: 8, justifyContent: "flex-end" }}>
        <span className="muted" style={{ marginInlineEnd: "auto" }}>
          {picked.length ? txn(picked.length, "{n} picked", "{n} picked") : tx("Click songs to pick them")}
        </span>
        <button className="btn" onClick={onClose}>{tx("Cancel")}</button>
        <button className="btn primary" disabled={!picked.length} onClick={add}>{picked.length ? txn(picked.length, "Add {n} song", "Add {n} songs") : tx("Add songs")}</button>
      </div>
    </Sheet>
  );
}
