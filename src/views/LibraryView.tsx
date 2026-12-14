// The library: every song you've added. Click a song to play it; the list
// you see (search included) becomes what plays next.
import { useMemo, useState } from "react";
import { api, fmtTime, formatBadge } from "../lib/api";
import { playAll, playTrack, songPlaying, toast, useStore } from "../lib/store";
import type { Track } from "../lib/types";
import { Cover, clickable, listKeys } from "../components/Controls";
import { IconFolder, IconPlay, IconPlus, IconX } from "../components/Icons";
import { PrepareButton, PrepareMark, PrepareStrip, usePrepared } from "../components/Prepare";
import { SongRow, matches } from "../components/SongPicker";
import { pickFiles } from "./FeelView";
import { yourComputer } from "../lib/os";

type SortKey = "added" | "title" | "artist" | "album" | "time";

function sorted(list: Track[], key: SortKey): Track[] {
  if (key === "added") return list;
  const v = (t: Track) =>
    key === "title" ? t.title : key === "artist" ? (t.artist ?? "") : key === "album" ? (t.album ?? "") : (t.duration ?? 0);
  return [...list].sort((a, b) => {
    const x = v(a);
    const y = v(b);
    return typeof x === "number" ? x - (y as number) : x.localeCompare(y as string, undefined, { sensitivity: "base" });
  });
}

export function LibraryView() {
  const library = useStore((s) => s.library);
  const queue = useStore((s) => s.queue);
  const queueIndex = useStore((s) => s.queueIndex);
  const player = useStore((s) => s.player);
  const progress = useStore((s) => s.analysisProgress);
  const [q, setQ] = useState("");
  const [sort, setSort] = useState<SortKey>("added");
  const list = useMemo(() => sorted(library.filter((t) => matches(t, q)), sort), [library, q, sort]);
  const playable = list.filter((t) => !t.error);
  const ready = usePrepared(library);
  const currentId = player?.track?.id;
  const playing = songPlaying(player);
  const upNext = queueIndex != null ? queue.slice(queueIndex + 1) : queue;
  const now = queueIndex != null ? queue[queueIndex] : undefined;

  const head = (key: SortKey, label: string, right = false) => (
    <button className={`lib-sort ${sort === key ? "on" : ""}`} style={right ? { justifyContent: "flex-end" } : undefined} onClick={() => setSort(sort === key ? "added" : key)} title={`Sort by ${label.toLowerCase()}`}>
      {label}
      {sort === key && " ↓"}
    </button>
  );

  return (
    <div className="lib">
      <div className="col" style={{ minWidth: 0, gap: 16 }}>
        <div className="col" style={{ gap: 12 }}>
          <div>
            <h1>Library</h1>
            <div className="muted" style={{ marginTop: 4 }}>
              {library.length} {library.length === 1 ? "song" : "songs"}{ready > 0 && ` · ${ready} ready for Song mode`} · click a song to play it
              {library.some((t) => t.error) && ` · ${library.filter((t) => t.error).length} can't be played`}
            </div>
          </div>
          <div className="row">
            <input className="search" style={{ marginRight: "auto" }} placeholder="Search title, artist, album" value={q} onChange={(e) => setQ(e.target.value)} />
            <button className="btn" onClick={() => pickFiles(false)}>
              <IconPlus /> Files
            </button>
            <button className="btn" onClick={() => pickFiles(true)}>
              <IconFolder /> Folder
            </button>
            <PrepareButton list={playable} filtered={!!q} />
            <button className="btn primary" disabled={!playable.length} onClick={() => playAll(playable)}>
              <IconPlay /> Play all
            </button>
          </div>
        </div>
        <PrepareStrip />
        {library.length === 0 ? (
          <div className="card" style={{ padding: 40, textAlign: "center" }}>
            <h2>Your library is empty</h2>
            <div className="muted" style={{ marginTop: 6 }}>
              Drag files or folders onto the window, or use the buttons above. Your files stay where they are.
            </div>
          </div>
        ) : (
          <div className="lib-list" onKeyDown={listKeys}>
            <div className="lib-row lib-head">
              <span />
              {head("title", "Title")}
              {head("artist", "Artist")}
              {head("album", "Album")}
              <span>Format</span>
              <span title="Ready for Song mode without a wait">Song mode</span>
              {head("time", "Time", true)}
            </div>
            {list.map((t) => {
              const p = progress[t.path];
              const current = t.id === currentId;
              return (
                <div
                  key={t.id}
                  className={`lib-row ${current ? "current" : ""} ${t.error ? "broken" : ""}`}
                  {...clickable(() => (t.error ? toast(`Can't play ${t.title}: ${t.error}`, "error") : playTrack(t, playable)))}
                  title={t.error ? `Can't play: ${t.error}` : `Play ${t.title}`}
                  data-id={t.id}
                >
                  <div className="song-cover" style={{ width: 36, height: 36 }}>
                    <Cover path={t.cover} />
                    {!t.error && <div className={`song-cover-play ${current ? "on" : ""}`}>{current && playing ? <span className="eq" /> : <IconPlay />}</div>}
                  </div>
                  <div style={{ minWidth: 0 }}>
                    <div className="ellipsis" style={{ fontWeight: 560 }}>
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
                  {t.error ? <span /> : <PrepareMark path={t.path} />}
                  <div className="tabular muted row" style={{ justifyContent: "flex-end", gap: 2 }}>
                    {!t.error && (
                      <button
                        className="icon-btn song-action"
                        title="Play next"
                        onClick={(e) => {
                          e.stopPropagation();
                          api.queueAdd([t.id]);
                          toast(`${t.title} plays next`);
                        }}
                      >
                        <IconPlus />
                      </button>
                    )}
                    <button
                      className="icon-btn song-action"
                      title={`Remove from library (the file stays on ${yourComputer})`}
                      onClick={(e) => {
                        e.stopPropagation();
                        api.libraryRemove([t.id]);
                        toast(`Removed ${t.title} from the library`);
                      }}
                    >
                      <IconX />
                    </button>
                    <span style={{ width: 34, textAlign: "right" }}>{fmtTime(t.duration)}</span>
                  </div>
                </div>
              );
            })}
            {q && list.length === 0 && <div className="faint" style={{ padding: 16 }}>Nothing matches “{q}”.</div>}
          </div>
        )}
      </div>
      <div className="card lib-queue" onKeyDown={listKeys}>
        {now && (
          <>
            <div className="card-head" style={{ marginBottom: 6 }}>
              <h3>Now playing</h3>
            </div>
            <SongRow t={now} current playing={playing} onPlay={() => api.transport(player?.listening ? "play" : "toggle")} />
          </>
        )}
        <div className="card-head" style={{ marginTop: now ? 14 : 0, marginBottom: 6 }}>
          <h3>Up next</h3>
          <span className="faint">{upNext.length}</span>
        </div>
        {upNext.length === 0 && <div className="faint" style={{ fontSize: 12.5 }}>Songs you add with + play right after the current one.</div>}
        {upNext.slice(0, 30).map((t, i) => {
          const index = (queueIndex ?? -1) + 1 + i;
          return <SongRow key={`${t.id}-${index}`} t={t} current={false} playing={false} onPlay={() => api.playIndex(index)} onRemove={() => api.queueRemove(index)} />;
        })}
        {upNext.length > 30 && (
          <div className="faint" style={{ fontSize: 12, padding: "6px 8px" }}>
            and {upNext.length - 30} more
          </div>
        )}
      </div>
    </div>
  );
}
