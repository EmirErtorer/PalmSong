// The song picker: a sheet over any page (⌘K, or click the song in the
// now-playing bar) to find and play a song without leaving where you are.
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useRef, useState } from "react";
import { api, fmtTime } from "../lib/api";
import { startListening } from "../lib/listen";
import { openPicker, playTrack, songPlaying, toast, useStore } from "../lib/store";
import type { Track } from "../lib/types";
import { pickFiles } from "../views/FeelView";
import { Cover, clickable } from "./Controls";
import { IconFolder, IconListen, IconPlay, IconPlus, IconX } from "./Icons";
import { thisComputer, yourComputer } from "../lib/os";

export function matches(t: Track, q: string) {
  if (!q) return true;
  const s = `${t.title} ${t.artist ?? ""} ${t.album ?? ""}`.toLowerCase();
  return q
    .toLowerCase()
    .split(/\s+/)
    .every((w) => s.includes(w));
}

/** One playable song row: click plays, + adds to Up Next. */
export function SongRow(props: {
  t: Track;
  current: boolean;
  playing: boolean;
  selected?: boolean;
  onPlay: () => void;
  onQueue?: () => void;
  onRemove?: () => void;
  progress?: string | null;
}) {
  const { t, current, playing, selected, onPlay, onQueue, onRemove, progress } = props;
  return (
    <div
      className={`song-row ${current ? "current" : ""} ${selected ? "selected" : ""} ${t.error ? "broken" : ""}`}
      {...clickable(() => (t.error ? toast(`Can't play ${t.title}: ${t.error}`, "error") : onPlay()))}
      // In the picker's list the keys in the search field choose.
      tabIndex={selected == null ? 0 : -1}
      title={t.error ? `Can't play: ${t.error}` : `Play ${t.title}`}
      data-id={t.id}
    >
      <div className="song-cover">
        <Cover path={t.cover} size={38} radius={8} />
        {!t.error && (
          <div className={`song-cover-play ${current ? "on" : ""}`}>{current && playing ? <span className="eq" /> : <IconPlay />}</div>
        )}
      </div>
      <div style={{ minWidth: 0, flex: 1 }}>
        <div className="ellipsis song-title">{t.title}</div>
        <div className="ellipsis faint song-sub">
          {t.error ? <span className="err-text">{t.error}</span> : progress ? progress : [t.artist, t.album].filter(Boolean).join(" · ") || "Unknown artist"}
        </div>
      </div>
      <span className="faint tabular song-time">{fmtTime(t.duration)}</span>
      {onQueue && !t.error && (
        <button
          className="icon-btn song-action"
          title="Play next"
          onClick={(e) => {
            e.stopPropagation();
            onQueue();
            toast(`${t.title} plays next`);
          }}
        >
          <IconPlus />
        </button>
      )}
      {onRemove && (
        <button
          className="icon-btn song-action"
          title="Remove from Up Next"
          onClick={(e) => {
            e.stopPropagation();
            onRemove();
          }}
        >
          <IconX />
        </button>
      )}
    </div>
  );
}

export function SongPicker() {
  const open = useStore((s) => s.picker);
  const library = useStore((s) => s.library);
  const queue = useStore((s) => s.queue);
  const queueIndex = useStore((s) => s.queueIndex);
  const player = useStore((s) => s.player);
  const [q, setQ] = useState("");
  const [sel, setSel] = useState(0);
  const input = useRef<HTMLInputElement>(null);
  const canListen = useStore((s) => s.canListen);
  const list = useMemo(() => library.filter((t) => matches(t, q)), [library, q]);
  const upNext = queueIndex != null ? queue.slice(queueIndex + 1, queueIndex + 6) : [];
  const currentId = player?.track?.id;
  const playing = songPlaying(player);

  useEffect(() => {
    if (open) {
      setQ("");
      setSel(0);
      setTimeout(() => input.current?.focus(), 30);
    }
  }, [open]);
  useEffect(() => setSel(0), [q]);
  useEffect(() => {
    document.querySelector(".picker .song-row.selected")?.scrollIntoView({ block: "nearest" });
  }, [sel]);

  const play = (t: Track) => {
    playTrack(t, q ? list : library);
    openPicker(false);
  };

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="sheet-backdrop"
          initial={{ opacity: 0 }}
          animate={{ opacity: 1 }}
          exit={{ opacity: 0 }}
          transition={{ duration: 0.15 }}
          onMouseDown={(e) => e.target === e.currentTarget && openPicker(false)}
        >
          <motion.div
            className="sheet picker"
            initial={{ opacity: 0, y: 16, scale: 0.98 }}
            animate={{ opacity: 1, y: 0, scale: 1 }}
            exit={{ opacity: 0, y: 10, scale: 0.98 }}
            transition={{ type: "spring", stiffness: 520, damping: 38 }}
            onKeyDown={(e) => {
              if (e.key === "Escape") openPicker(false);
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setSel((s) => Math.min(list.length - 1, s + 1));
              }
              if (e.key === "ArrowUp") {
                e.preventDefault();
                setSel((s) => Math.max(0, s - 1));
              }
              if (e.key === "Enter" && e.target === input.current && list[sel]) play(list[sel]);
            }}
          >
            <div className="row" style={{ gap: 8 }}>
              <input
                ref={input}
                className="search picker-search"
                placeholder="Find a song: title, artist or album"
                value={q}
                onChange={(e) => setQ(e.target.value)}
              />
              <button className="icon-btn" title="Close (Esc)" onClick={() => openPicker(false)}>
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
                  <b>Any sound on {thisComputer}</b>
                  <span className="faint">Feel Spotify, YouTube, a film: whatever is playing</span>
                </span>
              </button>
            )}
            {library.length === 0 ? (
              <div className="picker-empty">
                <h2>No songs yet</h2>
                <div className="muted">Add music files or a folder. They stay where they are on {yourComputer}.</div>
                <div className="row" style={{ justifyContent: "center", marginTop: 14 }}>
                  <button className="btn primary" onClick={() => pickFiles(false)}>
                    <IconPlus /> Add files
                  </button>
                  <button className="btn" onClick={() => pickFiles(true)}>
                    <IconFolder /> Add folder
                  </button>
                </div>
              </div>
            ) : (
              <div className="picker-list">
                {!q && upNext.length > 0 && (
                  <>
                    <div className="picker-section">Up next</div>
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
                <div className="picker-section">
                  {q ? `${list.length} ${list.length === 1 ? "match" : "matches"}` : `All songs · ${library.length}`}
                </div>
                {list.map((t, i) => (
                  <SongRow
                    key={t.id}
                    t={t}
                    current={t.id === currentId}
                    playing={playing}
                    selected={i === sel}
                    onPlay={() => play(t)}
                    onQueue={() => api.queueAdd([t.id])}
                  />
                ))}
                {q && list.length === 0 && <div className="faint" style={{ padding: 16 }}>Nothing matches “{q}”.</div>}
              </div>
            )}
            <div className="picker-foot faint">
              <span>
                <kbd>↑</kbd> <kbd>↓</kbd> choose · <kbd>↩</kbd> play · <kbd>esc</kbd> close
              </span>
              <span>
                <kbd>⌘</kbd> <kbd>K</kbd> opens this anywhere
              </span>
            </div>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
