// The queue, from the player bar on any page: what's playing, what's next
// (drag to reorder, × to remove, clear, save as a playlist), and what played.
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useState } from "react";
import { api, fmtTime } from "../lib/api";
import { recentlyPlayed, totalTime, useMusic } from "../lib/music";
import { createPlaylist } from "../lib/playlists";
import { playTrack, setState, songPlaying, toast, useStore } from "../lib/store";
import type { Track } from "../lib/types";
import { Cover } from "./Controls";
import { IconPlay, IconX } from "./Icons";
import { openSongMenu } from "./SongMenu";

function Row({
  t,
  current,
  playing,
  onPlay,
  onRemove,
  drag,
  drop,
  onMenu,
}: {
  t: Track;
  current?: boolean;
  playing?: boolean;
  onPlay: () => void;
  onRemove?: () => void;
  drag?: object;
  drop?: boolean;
  onMenu: (e: React.MouseEvent) => void;
}) {
  return (
    <div {...drag} className={`q-row ${current ? "current" : ""} ${drop ? "drop-above" : ""}`} onDoubleClick={onPlay} onContextMenu={onMenu} title={`Double-click to play ${t.title}`}>
      <div className="song-cover">
        <Cover path={t.cover} size={36} radius={7} />
        <button
          className={`song-cover-play ${current ? "on" : ""}`}
          title={`Play ${t.title}`}
          onClick={(e) => {
            e.stopPropagation();
            onPlay();
          }}
        >
          {current && playing ? <span className="eq" /> : <IconPlay />}
        </button>
      </div>
      <div style={{ minWidth: 0, flex: 1 }}>
        <div className="ellipsis" style={{ fontWeight: 560, fontSize: 13 }}>
          {t.title}
        </div>
        <div className="ellipsis faint" style={{ fontSize: 12 }}>
          {t.artist ?? "Unknown artist"}
        </div>
      </div>
      <span className="faint tabular" style={{ fontSize: 12 }}>
        {fmtTime(t.duration)}
      </span>
      {onRemove && (
        <button
          className="icon-btn q-remove"
          title="Remove from the queue"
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

export function QueuePanel() {
  useMusic();
  const open = useStore((s) => s.queueOpen);
  const queue = useStore((s) => s.queue);
  const index = useStore((s) => s.queueIndex);
  const player = useStore((s) => s.player);
  const library = useStore((s) => s.library);
  const playing = songPlaying(player);
  const [drag, setDrag] = useState<{ from: number; over: number } | null>(null);
  const [tab, setTab] = useState<"next" | "played">("next");
  const close = () => setState({ queueOpen: false });

  useEffect(() => {
    if (!open) return;
    const esc = (e: KeyboardEvent) => e.key === "Escape" && close();
    window.addEventListener("keydown", esc);
    return () => window.removeEventListener("keydown", esc);
  }, [open]);

  const start = (index ?? -1) + 1;
  const next = queue.slice(start);
  const now = index != null ? queue[index] : undefined;
  const history = recentlyPlayed(library, 30);
  const shown = next.slice(0, 200);

  const dragOf = (at: number) => ({
    draggable: true,
    onDragStart: (e: React.DragEvent) => {
      e.dataTransfer.effectAllowed = "move";
      setDrag({ from: at, over: at });
    },
    onDragOver: (e: React.DragEvent) => {
      if (!drag) return;
      e.preventDefault();
      const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
      const over = e.clientY > r.top + r.height / 2 ? at + 1 : at;
      if (over !== drag.over) setDrag({ ...drag, over });
    },
    onDrop: (e: React.DragEvent) => {
      e.preventDefault();
      if (drag && drag.from !== drag.over && drag.from + 1 !== drag.over) api.queueMove(drag.from, drag.over);
      setDrag(null);
    },
    onDragEnd: () => setDrag(null),
  });
  const dropAt = (at: number) => !!drag && drag.over === at && drag.from !== at && drag.from + 1 !== at;

  return (
    <AnimatePresence>
      {open && (
        <motion.aside
          className="queue-panel"
          initial={{ x: 24, opacity: 0 }}
          animate={{ x: 0, opacity: 1 }}
          exit={{ x: 24, opacity: 0 }}
          transition={{ type: "spring", stiffness: 420, damping: 38 }}
          aria-label="Queue"
        >
          <div className="row" style={{ gap: 6 }}>
            <div className="lib-tabs" role="tablist">
              <button className={`lib-tab ${tab === "next" ? "on" : ""}`} onClick={() => setTab("next")}>
                Up next
              </button>
              <button className={`lib-tab ${tab === "played" ? "on" : ""}`} onClick={() => setTab("played")}>
                Played
              </button>
            </div>
            <span style={{ flex: 1 }} />
            <button className="icon-btn" onClick={close} title="Close (Esc)">
              <IconX />
            </button>
          </div>
          {tab === "next" ? (
            <>
              {now && (
                <>
                  <div className="q-label">Now playing</div>
                  <Row t={now} current playing={playing} onPlay={() => api.transport("toggle")} onMenu={(e) => openSongMenu(e, [now], { kind: "other" })} />
                </>
              )}
              <div className="row q-label" style={{ gap: 8 }}>
                <span style={{ marginRight: "auto" }}>
                  Next · {next.length} {next.length === 1 ? "song" : "songs"}
                  {next.length > 0 && ` · ${totalTime(next)}`}
                </span>
                {next.length > 0 && (
                  <>
                    <button
                      className="q-link"
                      onClick={() => {
                        const p = createPlaylist(now ? [now, ...next] : next, "Saved queue");
                        toast(`Saved as ${p.name}`);
                        setState({ view: "playlists", playlistOpen: p.id, queueOpen: false });
                      }}
                    >
                      Save as playlist
                    </button>
                    <button className="q-link" onClick={() => api.queueClear()}>
                      Clear
                    </button>
                  </>
                )}
              </div>
              <div className="q-list">
                {shown.map((t, i) => {
                  const at = start + i;
                  return (
                    <Row
                      key={`${t.id}-${at}`}
                      t={t}
                      drag={dragOf(at)}
                      drop={dropAt(at)}
                      onPlay={() => api.playIndex(at)}
                      onRemove={() => api.queueRemove(at)}
                      onMenu={(e) => openSongMenu(e, [t], { kind: "queue", index: at })}
                    />
                  );
                })}
                {next.length > shown.length && <div className="faint" style={{ padding: 8, fontSize: 12 }}>and {next.length - shown.length} more</div>}
                {!next.length && <div className="faint" style={{ padding: "6px 2px", fontSize: 12.5 }}>Nothing next. Right-click a song and pick Play next or Add to the queue.</div>}
              </div>
            </>
          ) : (
            <div className="q-list">
              {history.map((t) => (
                <Row key={t.id} t={t} onPlay={() => playTrack(t, history)} onMenu={(e) => openSongMenu(e, [t], { kind: "other" })} />
              ))}
              {!history.length && <div className="faint" style={{ padding: "6px 2px", fontSize: 12.5 }}>Songs show up here after they've played for 30 seconds.</div>}
            </div>
          )}
        </motion.aside>
      )}
    </AnimatePresence>
  );
}
