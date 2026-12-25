// The open playlist's header: cover, name, actions.
import { useEffect, useRef, useState } from "react";
import type { Playlist, Track } from "../lib/types";
import { playAll, playShuffled } from "../lib/store";
import { deletePlaylist, dropDraft, exportM3u, hasContent, isBuiltIn, renamePlaylist, saveDraft } from "../lib/playlists";
import { totalTime } from "../lib/music";
import { useDismiss } from "./Controls";
import { IconCheck, IconPlay, IconPlus, IconShuffle } from "./Icons";
import { AddSongs } from "./AddSongs";
import { ListReady, PrepareButton } from "./Prepare";
import { CoverChooser, PlaylistArt } from "./PlaylistCover";
import { tx, txn } from "../i18n";

/** Cover, name and actions of the open list. */
export function PlaylistHead({ p, songs, making = false, onGone, about }: { p: Playlist; songs: Track[]; making?: boolean; onGone: () => void; about?: string }) {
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
        <div className="kicker-sm">{fixed ? tx("Automatic playlist") : p.smart ? tx("Smart playlist") : tx("Playlist")}</div>
        {fixed ? (
          <h1>{p.name}</h1>
        ) : (
          <input
            className="pl-name"
            value={name}
            aria-label={tx("Playlist name")}
            title={tx("Click to rename")}
            onChange={(e) => setName(e.target.value)}
            onBlur={() => (name.trim() ? renamePlaylist(p, name) : setName(p.name))}
            onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
          />
        )}
        <span className="muted">
          {about ? `${about} ` : ""}
          {txn(songs.length, "{n} song", "{n} songs")}
          {songs.length > 0 && ` · ${totalTime(songs)}`}
          {missing > 0 && " · " + tx("{missing} not found", { missing })}
          {p.smart && !fixed ? " · " + tx("updates automatically") : !p.smart && songs.length > 1 ? " · " + tx("drag to reorder") : ""}
        </span>
        <div className="row" style={{ gap: 8, flexWrap: "wrap" }}>
          {making && (
            <>
              <button className="btn primary" disabled={!hasContent(p)} title={hasContent(p) ? undefined : tx("Add a rule or a song first")} onClick={saveDraft}>
                <IconCheck />{" "}{tx("Create playlist")}</button>
              <button className="btn" onClick={dropDraft}>{tx("Cancel")}</button>
            </>
          )}
          <button className={`btn ${making ? "" : "primary"}`} disabled={!playable.length} onClick={() => playAll(playable)}>
            <IconPlay />{" "}{tx("Play")}</button>
          <button className="btn" disabled={playable.length < 2} onClick={() => playShuffled(playable)}>
            <IconShuffle />{" "}{tx("Shuffle")}</button>
          {!fixed && (
            <button className="btn" onClick={() => setAdding(true)}>
              <IconPlus />{" "}{tx("Add songs")}</button>
          )}
          {!making && <PrepareButton list={playable} filtered={false} />}
          {!making && <ExportButton p={p} songs={songs} />}
          {!fixed &&
            !making &&
            (sure ? (
              <button className="btn danger" onClick={() => (deletePlaylist(p), onGone())}>{tx("Delete {name}?", { name: p.name })}</button>
            ) : (
              <button className="btn ghost" onClick={() => setSure(true)} title={tx("Delete this playlist (the songs stay in the library)")}>{tx("Delete")}</button>
            ))}
        </div>
      </div>
      {adding && <AddSongs list={p} songs={songs} onClose={() => setAdding(false)} />}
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
      <button className="btn" disabled={!songs.length} aria-expanded={open} onClick={() => setOpen(!open)}>{tx("Export")}</button>
      {open && (
        <div className="menu left">
          <button onClick={() => go(false)} title={tx("An .m3u8 file other players on this computer can open")}>{tx("Playlist file…")}</button>
          <button onClick={() => go(true)} title={tx("Saves the playlist and lyrics. Songs not included.")}>{tx("Folder with lyrics…")}</button>
        </div>
      )}
    </div>
  );
}
