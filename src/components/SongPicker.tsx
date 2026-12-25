// ⌘K, or a click on the song in the now-playing bar: find and play a song,
// or do anything else by name, without leaving where you are.
import { fold, useSongSearch } from "../lib/search";
import { LyricHit } from "./LyricHit";
import { motion } from "motion/react";
import { useEffect, useMemo, useRef, useState } from "react";
import { api, fmtTime } from "../lib/api";
import { commandsFor, type Command } from "../lib/commands";
import { startListening } from "../lib/listen";
import { openPicker, playTrack, songPlaying, toast, useStore } from "../lib/store";
import type { Track } from "../lib/types";
import { pickFiles } from "../views/FeelView";
import { Cover, RowButton, clickable } from "./Controls";
import { IconFolder, IconListen, IconPlay, IconPlus, IconX } from "./Icons";
import { Overlay, rise } from "./Sheet";
import { fromRust, num, tx, txn } from "../i18n";
import { rich } from "../i18n/rich";
import { anySound, isMac, modKey } from "../lib/os";

/** One playable song row: click plays, + adds to Up Next. */
function SongRow(props: {
  t: Track;
  current: boolean;
  playing: boolean;
  selected?: boolean;
  onPlay: () => void;
  onQueue?: () => void;
  onRemove?: () => void;
  progress?: string | null;
  /** The search, to show the line of the words it was found in. */
  query?: string;
}) {
  const { t, current, playing, selected, onPlay, onQueue, onRemove, progress, query } = props;
  return (
    <div
      className={`song-row ${current ? "current" : ""} ${selected ? "selected" : ""} ${t.error ? "broken" : ""}`}
      {...clickable(() => (t.error ? toast(tx("Can't play {title}: {error}", { title: t.title, error: fromRust(t.error) }), "error") : onPlay()))}
      // In the picker's list the keys in the search field choose.
      tabIndex={selected == null ? 0 : -1}
      title={t.error ? tx("Can't play: {error}", { error: fromRust(t.error) }) : tx("Play {title}", { title: t.title })}
      data-id={t.id}
    >
      <div className="song-cover">
        <Cover path={t.cover} size={38} />
        {!t.error && (
          <div className={`song-cover-play ${current ? "on" : ""}`}>{current && playing ? <span className="eq" /> : <IconPlay />}</div>
        )}
      </div>
      <div style={{ minWidth: 0, flex: 1 }}>
        <div dir="auto" className="ellipsis song-title">{t.title}</div>
        <div dir="auto" className="ellipsis faint song-sub">
          {t.error ? <span className="err-text">{fromRust(t.error)}</span> : progress ? progress : [t.artist, t.album].filter(Boolean).join(" · ") || tx("Unknown artist")}
        </div>
        {query && <LyricHit t={t} q={query} />}
      </div>
      <span className="faint tabular song-time">{fmtTime(t.duration)}</span>
      {onQueue && !t.error && (
        <RowButton className="icon-btn song-action" title={tx("Play next")} onClick={() => {
            onQueue();
            toast(tx("{title} plays next", { title: t.title }));
          }}>
          <IconPlus />
        </RowButton>
      )}
      {onRemove && (
        <RowButton className="icon-btn song-action" title={tx("Remove from Up Next")} onClick={onRemove}>
          <IconX />
        </RowButton>
      )}
    </div>
  );
}

/** Songs drawn at most: typing finds the rest. */
const ROWS = 200;

export function SongPicker() {
  const open = useStore((s) => s.picker);
  const library = useStore((s) => s.library);
  const queue = useStore((s) => s.queue);
  const queueIndex = useStore((s) => s.queueIndex);
  const currentId = useStore((s) => s.player?.track?.id);
  const playing = useStore((s) => songPlaying(s.player));
  const [q, setQ] = useState("");
  const [sel, setSel] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const canListen = useStore((s) => s.canListen);
  const list = useSongSearch(library, q, true);
  const commands = useMemo(() => (open ? commandsFor(q) : []), [open, q]);
  const shown = list.slice(0, ROWS);
  const upNext = queueIndex != null ? queue.slice(queueIndex + 1, queueIndex + 6) : [];

  useEffect(() => {
    if (open) {
      setQ("");
      setSel(0);
      setTimeout(() => input.current?.focus(), 30);
    }
  }, [open]);
  // A song that starts with what was typed comes before things to do.
  useEffect(() => setSel(q && list[0] && fold(list[0].title).startsWith(fold(q)) ? commands.length : 0), [q, list, commands]);
  useEffect(() => {
    document.querySelector(".picker .selected")?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  const play = (t: Track) => {
    playTrack(t, q ? list : library);
    openPicker(false);
  };

  const run = (c: Command) => {
    openPicker(false);
    c.run();
  };

  return (
    <Overlay open={open} esc={false} onClose={() => openPicker(false)}>
      <motion.div
        className="sheet picker"
        {...rise}
        onKeyDown={(e) => {
          if (e.key === "Escape") openPicker(false);
          if (e.key === "ArrowDown") {
            e.preventDefault();
            setSel((s) => Math.min(commands.length + shown.length - 1, s + 1));
          }
          if (e.key === "ArrowUp") {
            e.preventDefault();
            setSel((s) => Math.max(0, s - 1));
          }
          if (e.key === "Enter" && e.target === input.current) {
            const song = list[sel - commands.length];
            if (commands[sel]) run(commands[sel]);
            else if (song) play(song);
          }
        }}
      >
        <div className="row" style={{ gap: 8 }}>
          <input
            ref={input}
            className="search picker-search"
            placeholder={tx("Search songs or actions")}
            value={q}
            onChange={(e) => setQ(e.target.value)}
          />
          <button className="icon-btn" title={tx("Close (Esc)")} onClick={() => openPicker(false)}>
            <IconX />
          </button>
        </div>
        {canListen && !q && (
          <button
            className="picker-listen"
            onClick={() => {
              startListening({ app: null });
              openPicker(false);
            }}
          >
            <IconListen />
            <span>
              <b>{anySound}</b>
              <span className="faint">{tx("Feel Spotify, YouTube or any other sound")}</span>
            </span>
          </button>
        )}
        {library.length === 0 ? (
          <div className="picker-empty">
            <h2>{tx("No songs yet")}</h2>
            <div className="muted">{isMac ? tx("Add music files or a folder. They stay where they are on your Mac.") : tx("Add music files or a folder. They stay where they are on your computer.")}</div>
            <div className="row" style={{ justifyContent: "center", marginTop: 14 }}>
              <button className="btn primary" onClick={() => pickFiles(false)}>
                <IconPlus />{" "}{tx("Add files")}</button>
              <button className="btn" onClick={() => pickFiles(true)}>
                <IconFolder />{" "}{tx("Add folder")}</button>
            </div>
          </div>
        ) : (
          <div className="picker-list">
            {!q && upNext.length > 0 && (
              <>
                <div className="picker-section">{tx("Up next")}</div>
                {upNext.map((t, i) => (
                  <SongRow
                    key={`q-${t.id}-${i}`}
                    t={t}
                    current={false}
                    playing={false}
                    onPlay={() => {
                      api.playIndex((queueIndex ?? 0) + 1 + i);
                      openPicker(false);
                    }}
                    onRemove={() => api.queueRemove((queueIndex ?? 0) + 1 + i)}
                  />
                ))}
              </>
            )}
            {commands.length > 0 && (
              <>
                <div className="picker-section">{tx("Do")}</div>
                {commands.map((c, i) => (
                  <button key={c.name + c.hint} className={`picker-do ${i === sel ? "selected" : ""}`} tabIndex={-1} onClick={() => run(c)}>
                    <c.icon />
                    <span className="ellipsis">{c.name}</span>
                    {c.hint && <span className="faint ellipsis">{c.hint}</span>}
                  </button>
                ))}
              </>
            )}
            <div className="picker-section">
              {q ? txn(list.length, "{n} match", "{n} matches") : tx("All songs · {n}", { n: num(library.length) })}
            </div>
            {shown.map((t, i) => (
              <SongRow
                key={t.id}
                t={t}
                current={t.id === currentId}
                playing={playing}
                selected={commands.length + i === sel}
                onPlay={() => play(t)}
                onQueue={() => api.queueAdd([t.id])}
                query={q}
              />
            ))}
            {q && list.length === 0 && commands.length === 0 && <div className="faint" style={{ padding: 16 }}>{tx("Nothing matches “{q}”.", { q })}</div>}
          </div>
        )}
        <div className="picker-foot faint">
          <span>
            <kbd>↑</kbd> {rich("<key>↓</key> choose · <key>↩</key> go · <key>esc</key> close", { key: (s) => <kbd>{s}</kbd> })}</span>
          <span>
            {rich("<key>{mod}</key> <key>K</key> opens this anywhere", { key: (s) => <kbd>{s}</kbd> }, { mod: modKey })}</span>
        </div>
      </motion.div>
    </Overlay>
  );
}
