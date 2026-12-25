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
import { num, tx, txc, txn } from "../i18n";
import { rich } from "../i18n/rich";

function RuleEditor({ p }: { p: Playlist }) {
  const r = p.smart!;
  const [text, setText] = useState(r.text);
  useEffect(() => setText(r.text), [p.id]);
  // Typing is saved a moment after it stops.
  useEffect(() => {
    if (text === r.text) return;
    const t = window.setTimeout(() => setRule(p, { ...r, text }), 400);
    return () => clearTimeout(t);
  }, [text]);
  const set = (x: Partial<SmartRule>) => setRule(p, { ...r, text, ...x });
  return (
    <div className="pl-rule">
      <span className="muted">{tx("Songs whose")}</span>
      <select value={r.field} onChange={(e) => set({ field: e.target.value as SmartRule["field"] })}>
        <option value="any">{tx("title, artist or album")}</option>
        <option value="title">{tx("title")}</option>
        <option value="artist">{tx("artist")}</option>
        <option value="album">{tx("album")}</option>
      </select>
      <span className="muted">{tx("has")}</span>
      <input className="search" placeholder={tx("any text")} value={text} onChange={(e) => setText(e.target.value)} />
      <label className="pl-check">
        <input type="checkbox" checked={r.ready} onChange={(e) => set({ ready: e.target.checked })} />{" "}{tx("ready for Song mode")}</label>
      <label className="pl-check">
        <input type="checkbox" checked={!!r.recent} onChange={(e) => set({ recent: e.target.checked ? 25 : null })} />{" "}
        {r.recent
          ? rich("only the last <n></n> added", { n: () => <input className="pl-num" type="number" min={1} max={999} value={r.recent!} onChange={(e) => set({ recent: Math.max(1, Number(e.target.value) || 1) })} /> })
          : tx("only the last added")}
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
      <span className="muted">{tx("Music that feels")}</span>
      <select value={r.feel ?? ""} onChange={(e) => set({ feel: pick<Feel>(e.target.value) })} aria-label={txc("mood of a song", "Feel")}>
        <option value="">{tx("any way")}</option>
        <option value="calm">{tx("calm")}</option>
        <option value="steady">{tx("steady")}</option>
        <option value="driving">{tx("driving")}</option>
      </select>
      <span className="muted">{tx("at")}</span>
      <select value={r.tempo ?? ""} onChange={(e) => set({ tempo: pick<TempoBand>(e.target.value) })} aria-label={tx("Tempo")}>
        <option value="">{tx("any tempo")}</option>
        <option value="slow">{tx("slow tempo, under 90 BPM")}</option>
        <option value="medium">{tx("medium tempo, 90–120")}</option>
        <option value="fast">{tx("fast tempo, over 120")}</option>
      </select>
      <select value={r.voice ?? ""} onChange={(e) => set({ voice: pick<"sung" | "instrumental">(e.target.value) })} aria-label={tx("Voice")}>
        <option value="">{tx("sung or not")}</option>
        <option value="sung">{tx("sung")}</option>
        <option value="instrumental">{txc("music", "instrumental")}</option>
      </select>
      <span className="muted">{tx("with words in")}</span>
      <select value={r.lang ?? ""} onChange={(e) => set({ lang: e.target.value || null })} aria-label={tx("Language of the words")}>
        <option value="">{tx("any language")}</option>
        {langs.map(([code, n]) => (
          <option key={code} value={code}>
            {langName(code)} ({n})
          </option>
        ))}
      </select>
      <label className="pl-check">
        <input type="checkbox" checked={!!r.translated} onChange={(e) => set({ translated: e.target.checked })} />{" "}{tx("translated")}</label>
      {asksMusic(r) && (
        <div className="faint pl-rule-note">{tx("Feel, tempo and voice are known for songs played or prepared in PalmSong: {known} of {all} so far. Each one played joins in.", { known: num(known), all: num(library.length) })}</div>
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
          <button className="btn primary" disabled={!playable.length} onClick={() => playAll(playable)}>
            <IconPlay />{" "}{tx("Play")}</button>
          <button className="btn" disabled={playable.length < 2} onClick={() => playShuffled(playable)}>
            <IconShuffle />{" "}{tx("Shuffle")}</button>
          {!p.smart && (
            <button className="btn" onClick={() => setAdding(true)}>
              <IconPlus />{" "}{tx("Add songs")}</button>
          )}
          <PrepareButton list={playable} filtered={false} />
          <ExportButton p={p} songs={songs} />
          {!fixed &&
            (sure ? (
              <button className="btn danger" onClick={() => (deletePlaylist(p), onGone())}>{tx("Delete {name}?", { name: p.name })}</button>
            ) : (
              <button className="btn ghost" onClick={() => setSure(true)} title={tx("Delete this playlist (the songs stay in the library)")}>{tx("Delete")}</button>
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
