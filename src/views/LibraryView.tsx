import { AnimatePresence, motion } from "motion/react";
import { useMemo, useState } from "react";
import { api, fmtTime, formatBadge } from "../lib/api";
import { useStore } from "../lib/store";
import type { Track } from "../lib/types";
import { Cover } from "../components/Controls";
import { IconFolder, IconPlay, IconPlus, IconX } from "../components/Icons";
import { pickFiles } from "./FeelView";

function matches(t: Track, q: string) {
  if (!q) return true;
  const s = `${t.title} ${t.artist ?? ""} ${t.album ?? ""}`.toLowerCase();
  return q
    .toLowerCase()
    .split(/\s+/)
    .every((w) => s.includes(w));
}

export function LibraryView() {
  const library = useStore((s) => s.library);
  const queue = useStore((s) => s.queue);
  const queueIndex = useStore((s) => s.queueIndex);
  const player = useStore((s) => s.player);
  const progress = useStore((s) => s.analysisProgress);
  const [q, setQ] = useState("");
  const list = useMemo(() => library.filter((t) => matches(t, q)), [library, q]);
  const playable = list.filter((t) => !t.error);
  const currentId = player?.track?.id;

  const playFrom = (t: Track) => {
    const ids = playable.map((x) => x.id);
    const idx = ids.indexOf(t.id);
    if (idx >= 0) api.queueSet(ids, idx);
  };

  return (
    <div className="lib">
      <div className="col" style={{ minWidth: 0, gap: 16 }}>
        <div className="row" style={{ justifyContent: "space-between", alignItems: "flex-end" }}>
          <div>
            <h1>Library</h1>
            <div className="muted" style={{ marginTop: 4 }}>
              {library.length} {library.length === 1 ? "track" : "tracks"}
              {library.some((t) => t.error) && ` · ${library.filter((t) => t.error).length} can't be played`}
            </div>
          </div>
          <div className="row">
            <input className="search" placeholder="Search title, artist, album" value={q} onChange={(e) => setQ(e.target.value)} />
            <button className="btn" onClick={() => pickFiles(false)}>
              <IconPlus /> Files
            </button>
            <button className="btn" onClick={() => pickFiles(true)}>
              <IconFolder /> Folder
            </button>
            <button className="btn primary" disabled={!playable.length} onClick={() => playable[0] && playFrom(playable[0])}>
              <IconPlay /> Play all
            </button>
          </div>
        </div>
        {library.length === 0 ? (
          <div className="card" style={{ padding: 40, textAlign: "center" }}>
            <h2>Your library is empty</h2>
            <div className="muted" style={{ marginTop: 6 }}>
              Drag files or folders onto the window, or use the buttons above.
            </div>
          </div>
        ) : (
          <div className="lib-list">
            <div className="lib-row lib-head" style={{ background: "none" }}>
              <span />
              <span>Title</span>
              <span>Artist</span>
              <span>Album</span>
              <span>Format</span>
              <span style={{ textAlign: "right" }}>Time</span>
            </div>
            {list.map((t) => {
              const p = progress[t.path];
              return (
                <div
                  key={t.id}
                  className={`lib-row ${t.id === currentId ? "current" : ""}`}
                  onDoubleClick={() => !t.error && playFrom(t)}
                  title={t.error ? `Can't play: ${t.error}` : "Double-click to play"}
                >
                  <Cover path={t.cover} />
                  <div style={{ minWidth: 0 }}>
                    <div className="ellipsis" style={{ fontWeight: 560, opacity: t.error ? 0.6 : 1 }}>
                      {t.title}
                    </div>
                    {t.error ? (
                      <div className="err-text ellipsis">{t.error}</div>
                    ) : p != null ? (
                      <div className="faint ellipsis" style={{ fontSize: 11 }}>
                        Analysing {Math.round(p * 100)}%
                      </div>
                    ) : null}
                  </div>
                  <div className="ellipsis muted">{t.artist ?? "–"}</div>
                  <div className="ellipsis muted">{t.album ?? "–"}</div>
                  <div>{!t.error && <span className="badge">{formatBadge(t)}</span>}</div>
                  <div className="tabular muted row" style={{ justifyContent: "flex-end", gap: 4 }}>
                    {!t.error && (
                      <button className="icon-btn" style={{ width: 24, height: 24 }} title="Add to queue" onClick={() => api.queueAdd([t.id])}>
                        <IconPlus style={{ width: 14, height: 14 }} />
                      </button>
                    )}
                    {fmtTime(t.duration)}
                  </div>
                </div>
              );
            })}
          </div>
        )}
      </div>
      <div className="card" style={{ alignSelf: "start", position: "sticky", top: 0, maxHeight: "calc(100vh - 170px)", overflow: "auto" }}>
        <div className="card-head">
          <h3>Queue</h3>
          <span className="faint">{queue.length}</span>
        </div>
        {queue.length === 0 && <div className="faint">Double-click a track to start a queue.</div>}
        <AnimatePresence initial={false}>
          {queue.map((t, i) => (
            <motion.div
              key={`${t.id}-${i}`}
              layout
              initial={{ opacity: 0, x: 10 }}
              animate={{ opacity: 1, x: 0 }}
              exit={{ opacity: 0, x: -10 }}
              className={`queue-item ${i === queueIndex ? "current" : ""}`}
              onDoubleClick={() => api.playIndex(i)}
            >
              <Cover path={t.cover} size={32} radius={6} />
              <div style={{ minWidth: 0, flex: 1 }}>
                <div className="ellipsis" style={{ fontWeight: 560, fontSize: 12.5 }}>
                  {i === queueIndex && <span className="hot-text">▶ </span>}
                  {t.title}
                </div>
                <div className="ellipsis faint" style={{ fontSize: 11.5 }}>
                  {t.artist ?? "–"}
                </div>
              </div>
              <button className="icon-btn" style={{ width: 24, height: 24 }} onClick={() => api.queueRemove(i)} title="Remove">
                <IconX style={{ width: 13, height: 13 }} />
              </button>
            </motion.div>
          ))}
        </AnimatePresence>
      </div>
    </div>
  );
}
