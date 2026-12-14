// The library: every song you've added, and your playlists. Click a song to
// play it; the list you see (search included) becomes what plays next.
import { useLayoutEffect, useMemo, useRef, useState } from "react";
import { api, fmtTime, formatBadge } from "../lib/api";
import { playAll, playTrack, songPlaying, toast, useStore } from "../lib/store";
import type { Track } from "../lib/types";
import { Cover, clickable, listKeys } from "../components/Controls";
import { IconFolder, IconPlay, IconPlus, IconX } from "../components/Icons";
import { PrepareButton, PrepareMark, PrepareStrip, usePrepared } from "../components/Prepare";
import { SongRow, matches } from "../components/SongPicker";
import { AddToPlaylist, PlaylistHead, PlaylistShelf } from "../components/Playlists";
import { BUILT_IN, moveEntry, removeAt, songsOf } from "../lib/playlists";
import { pickFiles } from "./FeelView";
import { yourComputer } from "../lib/os";

type SortKey = "added" | "title" | "artist" | "album" | "time";

type Row = { t: Track; i: number };

function sorted(list: Row[], key: SortKey): Row[] {
  if (key === "added") return list;
  const v = ({ t }: Row) =>
    key === "title" ? t.title : key === "artist" ? (t.artist ?? "") : key === "album" ? (t.album ?? "") : (t.duration ?? 0);
  return [...list].sort((a, b) => {
    const x = v(a);
    const y = v(b);
    return typeof x === "number" ? x - (y as number) : x.localeCompare(y as string, undefined, { sensitivity: "base" });
  });
}

// The open list stays open when you come back to the library.
let lastList: string | null = null;

/** Height of a song row (fixed, so only the rows on screen are drawn). */
const ROW_H = 48;

/** The rows of a long list that are on screen, plus some either side:
 * [first, end). Follows the nearest scrolling parent. */
function useVisibleRows(body: React.RefObject<HTMLDivElement | null>, count: number): [number, number] {
  const [win, setWin] = useState<[number, number]>([0, Math.min(count, 60)]);
  useLayoutEffect(() => {
    const el = body.current;
    if (!el) return;
    let scroller: HTMLElement | null = el.parentElement;
    while (scroller && !/(auto|scroll)/.test(getComputedStyle(scroller).overflowY)) scroller = scroller.parentElement;
    const target: HTMLElement | Window = scroller ?? window;
    const update = () => {
      const r = el.getBoundingClientRect();
      const view = scroller ? scroller.getBoundingClientRect() : { top: 0, height: window.innerHeight };
      const from = view.top - r.top;
      const first = Math.max(0, Math.floor(from / ROW_H) - 12);
      const end = Math.min(count, Math.ceil((from + view.height) / ROW_H) + 12);
      setWin((w) => (w[0] === first && w[1] === end ? w : [first, Math.max(first, end)]));
    };
    update();
    target.addEventListener("scroll", update, { passive: true });
    window.addEventListener("resize", update);
    return () => {
      target.removeEventListener("scroll", update);
      window.removeEventListener("resize", update);
    };
  }, [body, count]);
  return win;
}

export function LibraryView() {
  const library = useStore((s) => s.library);
  const playlists = useStore((s) => s.playlists);
  const prepared = useStore((s) => s.prepared);
  const [listId, setListId] = useState<string | null>(lastList);
  const pick = (id: string | null) => {
    lastList = id;
    setListId(id);
  };
  const open = listId ? (BUILT_IN.find((p) => p.id === listId) ?? playlists.find((p) => p.id === listId) ?? null) : null;
  const own = open && !open.smart ? open : null;
  const songs = useMemo(() => (open ? songsOf(open, library, prepared) : library), [open, library, prepared]);
  const [drag, setDrag] = useState<{ from: number; over: number } | null>(null);
  const queue = useStore((s) => s.queue);
  const queueIndex = useStore((s) => s.queueIndex);
  const player = useStore((s) => s.player);
  const progress = useStore((s) => s.analysisProgress);
  const [q, setQ] = useState("");
  const [sort, setSort] = useState<SortKey>("added");
  const rows = useMemo(() => sorted(songs.map((t, i) => ({ t, i })).filter(({ t }) => matches(t, q)), sort), [songs, q, sort]);
  const list = rows.map((r) => r.t);
  const playable = list.filter((t) => !t.error);
  const canDrag = !!own && !q && sort === "added";
  const ready = usePrepared(library);
  const currentId = player?.track?.id;
  const playing = songPlaying(player);
  const upNext = queueIndex != null ? queue.slice(queueIndex + 1) : queue;
  const now = queueIndex != null ? queue[queueIndex] : undefined;
  const body = useRef<HTMLDivElement>(null);
  const win = useVisibleRows(body, rows.length);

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
          <PlaylistShelf selected={open?.id ?? null} onSelect={pick} />
          {open ? (
            <PlaylistHead p={open} songs={songs} onGone={() => pick(null)} />
          ) : (
          <div>
            <h1>Library</h1>
            <div className="muted" style={{ marginTop: 4 }}>
              {library.length} {library.length === 1 ? "song" : "songs"}{ready > 0 && ` · ${ready} ready for Song mode`} · click a song to play it
              {library.some((t) => t.error) && ` · ${library.filter((t) => t.error).length} can't be played`}
            </div>
          </div>
          )}
          <div className="row">
            <input className="search" style={{ marginRight: "auto" }} placeholder="Search title, artist, album" value={q} onChange={(e) => setQ(e.target.value)} />
            {!open && (
              <>
                <button className="btn" onClick={() => pickFiles(false)}>
                  <IconPlus /> Files
                </button>
                <button className="btn" onClick={() => pickFiles(true)}>
                  <IconFolder /> Folder
                </button>
              </>
            )}
            <PrepareButton list={playable} filtered={!!q} />
            <button className="btn primary" disabled={!playable.length} onClick={() => playAll(playable)}>
              <IconPlay /> Play all
            </button>
          </div>
        </div>
        <PrepareStrip />
        {open && songs.length === 0 ? (
          <div className="card" style={{ padding: 40, textAlign: "center" }}>
            <h2>{own ? "Nothing in this playlist yet" : "No songs match"}</h2>
            <div className="muted" style={{ marginTop: 6 }}>
              {own ? "In All songs, use the list button on a song to add it here." : open.smart && open.id.startsWith("built:ready") ? "Songs show up here once they're ready for Song mode." : "Change the rule above, or add more songs to the library."}
            </div>
          </div>
        ) : library.length === 0 ? (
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
            <div ref={body} style={{ paddingTop: win[0] * ROW_H, paddingBottom: Math.max(0, rows.length - win[1]) * ROW_H }}>
            {rows.slice(win[0], win[1]).map(({ t, i }) => {
              const p = progress[t.path];
              const current = t.id === currentId;
              const dragProps = canDrag
                ? {
                    draggable: true,
                    onDragStart: (e: React.DragEvent) => {
                      e.dataTransfer.effectAllowed = "move";
                      setDrag({ from: i, over: i });
                    },
                    onDragOver: (e: React.DragEvent) => {
                      if (!drag) return;
                      e.preventDefault();
                      const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                      const over = e.clientY > r.top + r.height / 2 ? i + 1 : i;
                      if (over !== drag.over) setDrag({ ...drag, over });
                    },
                    onDrop: (e: React.DragEvent) => {
                      e.preventDefault();
                      if (drag && own) moveEntry(own, drag.from, drag.over);
                      setDrag(null);
                    },
                    onDragEnd: () => setDrag(null),
                  }
                : {};
              const mark = drag && drag.from !== i && drag.from + 1 !== drag.over ? (drag.over === i ? "drop-above" : drag.over === i + 1 && i === songs.length - 1 ? "drop-below" : "") : "";
              return (
                <div
                  key={own ? `${t.id}-${i}` : t.id}
                  {...dragProps}
                  className={`lib-row ${current ? "current" : ""} ${t.error ? "broken" : ""} ${drag?.from === i ? "dragging" : ""} ${mark}`}
                  {...clickable(() => (t.error ? toast(`Can't play ${t.title}: ${t.error}`, "error") : playTrack(t, playable)))}
                  title={t.error ? (t.error === "file not found" ? `${t.title}: the file isn't there any more (${t.path})` : `Can't play: ${t.error}`) : `Play ${t.title}`}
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
                    {!t.error && <AddToPlaylist tracks={[t]} onPick={pick} />}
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
                    {own ? (
                      <button
                        className="icon-btn song-action"
                        title="Remove from this playlist"
                        onClick={(e) => {
                          e.stopPropagation();
                          removeAt(own, i);
                        }}
                      >
                        <IconX />
                      </button>
                    ) : !open ? (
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
                    ) : null}
                    <span style={{ width: 34, textAlign: "right" }}>{fmtTime(t.duration)}</span>
                  </div>
                </div>
              );
            })}
            </div>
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
