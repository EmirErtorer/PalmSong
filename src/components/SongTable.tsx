// The list of songs used everywhere songs are listed (library, playlists,
// albums, artists). Click selects (⌘ adds, ⇧ extends), double-click or
// Enter plays, right-click or "…" opens the song menu, the heart marks a
// favourite. Only the rows on screen are drawn.
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { fmtTime, formatBadge } from "../lib/api";
import { isFav, setFav, sortSongs, useMusic, type Sort, type SortKey } from "../lib/music";
import { moveEntry, removeIndexes } from "../lib/playlists";
import { askConfirm, playTrack, songPlaying, toast, useStore } from "../lib/store";
import { api } from "../lib/api";
import type { Playlist, Track } from "../lib/types";
import { Cover } from "./Controls";
import { IconHeart, IconMore, IconPlay } from "./Icons";
import { PrepareMark } from "./Prepare";
import { LyricsBadge } from "./LyricsBadge";
import { LyricHit } from "./LyricHit";
import { searchBy } from "../lib/search";
import { useFacts } from "../lib/facts";
import { openSongMenu, type SongPlace } from "./SongMenu";
import { yourComputer } from "../lib/os";

/** Height of a song row (fixed, so only the rows on screen are drawn). */
export const ROW_H = 48;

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

let pen: CanvasRenderingContext2D | null = null;
/** How wide a column of names needs to be: as its longest one, within
 *  reason, so short names don't leave the columns far apart. */
function widthOf(names: Iterable<string | null | undefined>, least: number, most: number): number {
  pen ??= document.createElement("canvas").getContext("2d")!;
  pen.font = getComputedStyle(document.body).font;
  let w = least;
  for (const n of new Set(names)) {
    if (n) w = Math.max(w, Math.ceil(pen.measureText(n).width) + 4);
    if (w >= most) return most;
  }
  return w;
}

export function SongTable({
  songs,
  query = "",
  where,
  list,
  albumView = false,
  emptyText,
}: {
  songs: Track[];
  query?: string;
  /** What the remove item and Delete do. */
  where: "library" | "playlist" | "other";
  /** The playlist shown, when it's one of yours (reorder, remove). */
  list?: Playlist | null;
  /** An album: track numbers instead of covers, no album column. */
  albumView?: boolean;
  emptyText?: string;
}) {
  useMusic();
  const player = useStore((s) => s.player);
  const progress = useStore((s) => s.analysisProgress);
  const [sort, setSort] = useState<Sort>({ key: "added", desc: false });
  // With no column sort, the library shows the best matches first; a
  // playlist keeps its own order.
  const rank = where !== "playlist" && sort.key === "added" && !sort.desc;
  // Again when the songs' words arrive: they're searched too.
  const facts = useFacts();
  const rows = useMemo(() => sortSongs(searchBy(songs.map((t, i) => ({ t, i })), query, (r) => r.t, rank), sort), [songs, query, sort, rank, facts]);
  const columns = useMemo(
    () =>
      ({
        "--artist": `${widthOf(songs.map((t) => t.artist), 64, 190)}px`,
        "--album": `${widthOf(songs.map((t) => t.album), 64, 220)}px`,
      }) as React.CSSProperties,
    [songs],
  );
  const playable = useMemo(() => rows.map((r) => r.t).filter((t) => !t.error), [rows]);
  const [sel, setSel] = useState<Set<number>>(new Set());
  const anchor = useRef<number | null>(null);
  const [drag, setDrag] = useState<{ from: number; over: number } | null>(null);
  const canDrag = !!list && !query && sort.key === "added" && !sort.desc;
  const currentId = player?.track?.id;
  const playing = songPlaying(player);
  const body = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const win = useVisibleRows(body, rows.length);

  // A new list starts with nothing selected.
  useEffect(() => {
    setSel(new Set());
    anchor.current = null;
  }, [songs, query]);

  const place = (picked: number[]): SongPlace =>
    where === "playlist" && list ? { kind: "playlist", list, indexes: picked.map((k) => rows[k].i) } : where === "library" ? { kind: "library" } : { kind: "other" };
  const picked = () => [...sel].sort((a, b) => a - b);

  const click = (k: number, e: React.MouseEvent) => {
    const next = new Set(e.metaKey || e.ctrlKey ? sel : []);
    if (e.shiftKey && anchor.current != null) {
      const [a, b] = [Math.min(anchor.current, k), Math.max(anchor.current, k)];
      for (let x = a; x <= b; x++) next.add(x);
    } else if ((e.metaKey || e.ctrlKey) && sel.has(k)) {
      next.delete(k);
    } else {
      next.add(k);
      anchor.current = k;
    }
    setSel(next);
  };

  const play = (t: Track) => (t.error ? toast(`Can't play ${t.title}: ${t.error}`, "error") : playTrack(t, playable));

  const remove = async (ks: number[]) => {
    if (!ks.length) return;
    if (where === "playlist" && list) return removeIndexes(list, ks.map((k) => rows[k].i));
    if (where !== "library") return;
    const ts = ks.map((k) => rows[k].t);
    const sure =
      ts.length === 1 ||
      (await askConfirm({ title: `Remove ${ts.length} songs from the library?`, text: `The files stay on ${yourComputer}.`, yes: "Remove", danger: true }));
    if (!sure) return;
    await api.libraryRemove(ts.map((t) => t.id));
    toast(ts.length === 1 ? `Removed ${ts[0].title} from the library` : `Removed ${ts.length} songs from the library`);
  };

  // Keys while the list has focus.
  const keys = (e: React.KeyboardEvent) => {
    const ks = picked();
    const last = ks.length ? (anchor.current ?? ks[ks.length - 1]) : -1;
    const move = (to: number) => {
      to = Math.max(0, Math.min(rows.length - 1, to));
      const next = new Set(e.shiftKey ? sel : []);
      next.add(to);
      if (!e.shiftKey) anchor.current = to;
      setSel(next);
      const scroller = body.current?.closest(".view") as HTMLElement | null;
      const r = body.current?.getBoundingClientRect();
      if (scroller && r) {
        const y = r.top + to * ROW_H;
        const v = scroller.getBoundingClientRect();
        if (y < v.top + 60) scroller.scrollBy({ top: y - v.top - 60 });
        else if (y + ROW_H > v.bottom - 20) scroller.scrollBy({ top: y + ROW_H - v.bottom + 20 });
      }
    };
    if (e.key === "ArrowDown") (e.preventDefault(), move(last + 1));
    else if (e.key === "ArrowUp") (e.preventDefault(), move(last < 0 ? 0 : last - 1));
    else if (e.key === "Enter" && ks.length) {
      e.preventDefault();
      const ts = ks.map((k) => rows[k].t).filter((t) => !t.error);
      if (ts.length) playTrack(ts[0], ts.length > 1 ? ts : playable);
    } else if ((e.key === "Backspace" || e.key === "Delete") && ks.length) {
      e.preventDefault();
      remove(ks);
    } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "a") {
      e.preventDefault();
      setSel(new Set(rows.map((_, k) => k)));
    } else if (e.key === "Escape") setSel(new Set());
  };

  const head = (key: SortKey, label: string, right = false) => (
    <button
      className={`lib-sort ${sort.key === key ? "on" : ""}`}
      style={right ? { justifyContent: "flex-end" } : undefined}
      onClick={() => setSort(sort.key !== key ? { key, desc: false } : !sort.desc ? { key, desc: true } : { key: "added", desc: false })}
      title={`Sort by ${label.toLowerCase()} (again: the other way, a third time: as added)`}
    >
      {label}
      {sort.key === key && (sort.desc ? " ↑" : " ↓")}
    </button>
  );

  if (!songs.length) return emptyText ? <div className="faint lib-empty">{emptyText}</div> : null;

  return (
    <div className={`lib-list ${albumView ? "album-list" : ""}`} style={columns} ref={box} tabIndex={0} onKeyDown={keys} aria-label="Songs" aria-multiselectable>
      <div className="lib-row lib-head">
        <span>{albumView ? "#" : ""}</span>
        {head("title", "Title")}
        {head("artist", "Artist")}
        {albumView ? <span /> : head("album", "Album")}
        {head("year", "Year")}
        <span>Format</span>
        <span>Lyrics</span>
        <span className="lib-mid" title="Ready for Song mode without a wait">Song mode</span>
        {head("time", "Time", true)}
        <span />
      </div>
      <div ref={body} style={{ paddingTop: win[0] * ROW_H, paddingBottom: Math.max(0, rows.length - win[1]) * ROW_H }}>
        {rows.slice(win[0], win[1]).map(({ t, i }, n) => {
          const k = win[0] + n;
          const p = progress[t.path];
          const current = t.id === currentId;
          const fav = isFav(t.id);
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
                  if (drag && list) moveEntry(list, drag.from, drag.over);
                  setDrag(null);
                },
                onDragEnd: () => setDrag(null),
              }
            : {};
          const mark = drag && drag.from !== i && drag.from + 1 !== drag.over ? (drag.over === i ? "drop-above" : drag.over === i + 1 && i === songs.length - 1 ? "drop-below" : "") : "";
          return (
            <div
              key={list ? `${t.id}-${i}` : t.id}
              {...dragProps}
              className={`lib-row ${current ? "current" : ""} ${sel.has(k) ? "selected" : ""} ${t.error ? "broken" : ""} ${drag?.from === i ? "dragging" : ""} ${mark}`}
              onClick={(e) => click(k, e)}
              onDoubleClick={() => play(t)}
              onContextMenu={(e) => {
                const ks = sel.has(k) ? picked() : [k];
                if (!sel.has(k)) {
                  setSel(new Set([k]));
                  anchor.current = k;
                }
                openSongMenu(e, ks.map((x) => rows[x].t), place(ks));
              }}
              title={t.error ? (t.error === "file not found" ? `${t.title}: the file isn't there any more (${t.path})` : `Can't play: ${t.error}`) : undefined}
              data-id={t.id}
              aria-selected={sel.has(k)}
            >
              <div className={`song-cover ${albumView ? "album-no tabular" : ""}`} style={{ width: 36, height: 36 }}>
                {albumView ? <span className="album-no-n">{t.track_number ?? ""}</span> : <Cover path={t.cover} />}
                {!t.error && (
                  <button
                    className={`song-cover-play ${current ? "on" : ""}`}
                    title={`Play ${t.title}`}
                    onClick={(e) => {
                      e.stopPropagation();
                      play(t);
                    }}
                  >
                    {current && playing ? <span className="eq" /> : <IconPlay />}
                  </button>
                )}
              </div>
              <div className="lib-title">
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
                  ) : query ? (
                    <LyricHit t={t} q={query} />
                  ) : null}
                </div>
                {!t.error && (
                  <button
                    className={`icon-btn heart ${fav ? "on" : ""}`}
                    aria-pressed={fav}
                    title={fav ? "Remove from Favourites" : "Add to Favourites"}
                    onClick={(e) => {
                      e.stopPropagation();
                      setFav([t.id], !fav);
                    }}
                  >
                    <IconHeart filled={fav} />
                  </button>
                )}
              </div>
              <div className="ellipsis muted">{t.artist ?? "–"}</div>
              <div className="ellipsis muted">{albumView ? "" : (t.album ?? "–")}</div>
              <div className="muted tabular">{t.year ?? ""}</div>
              <div>{!t.error && <span className="badge">{formatBadge(t)}</span>}</div>
              <div>{!t.error && <LyricsBadge facts={facts[t.path]} />}</div>
              <div className="lib-mid">{!t.error && <PrepareMark path={t.path} />}</div>
              <div className="tabular muted lib-time">{fmtTime(t.duration)}</div>
              <div>
                <button
                  className="icon-btn song-action"
                  title="More"
                  onClick={(e) => {
                    const ks = sel.has(k) ? picked() : [k];
                    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
                    openSongMenu({ clientX: r.left - 180, clientY: r.bottom + 4, stopPropagation: () => e.stopPropagation() }, ks.map((x) => rows[x].t), place(ks));
                  }}
                >
                  <IconMore />
                </button>
              </div>
            </div>
          );
        })}
      </div>
      {query && rows.length === 0 && <div className="faint" style={{ padding: 16 }}>Nothing matches “{query}”.</div>}
      {sel.size > 1 && (
        <div className="sel-bar">
          <span>{sel.size} songs selected</span>
          <button
            className="btn small"
            onClick={(e) => {
              const ks = picked();
              openSongMenu(e, ks.map((x) => rows[x].t), place(ks));
            }}
          >
            Actions…
          </button>
          <button className="btn small" onClick={() => setFav(picked().map((x) => rows[x].t.id), true)}>
            <IconHeart /> Favourite
          </button>
          <button className="btn small ghost" onClick={() => setSel(new Set())}>
            Clear
          </button>
        </div>
      )}
    </div>
  );
}
