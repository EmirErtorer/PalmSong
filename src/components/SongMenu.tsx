// The menu for songs: right-click a song (or a selection of songs) anywhere,
// or use its "…" button. One place for every song action.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useDismiss } from "./Controls";
import { createPortal } from "react-dom";
import { api } from "../lib/api";
import { albumKey, isFav, setFav, splitArtists } from "../lib/music";
import { addToPlaylist, createPlaylist, draftSmart, removeIndexes, removeSongs } from "../lib/playlists";
import { askConfirm, getState, loadPrepared, playTrack, prepareSongs, setState, toast, useStore } from "../lib/store";
import type { Playlist, Track } from "../lib/types";
import { shareLyric } from "./ShareCard";
import { editDetails } from "./EditDetails";
import { canFindAlike, closest } from "../lib/alike";
import { size } from "../lib/size";
import { CLOSE } from "../lib/smart";
import {
  IconAlbum,
  IconBolt,
  IconCheck,
  IconFolder,
  IconHeart,
  IconList,
  IconListMinus,
  IconNote,
  IconPencil,
  IconPerson,
  IconPlay,
  IconPlayNext,
  IconPlus,
  IconQueue,
  IconShare,
  IconSimilar,
  IconTrash,
  IconX,
  IconSpark,
} from "./Icons";
import { fromRust, rtl, tx, txn } from "../i18n";
import { isMac, os } from "../lib/os";

/** Where the songs came from, for the "remove" item. */
export type SongPlace =
  | { kind: "library" }
  | { kind: "playlist"; list: Playlist; indexes: number[] }
  | { kind: "smart"; list: Playlist; ids: string[] }
  | { kind: "queue"; index: number }
  /** The song that's playing, in the player bar. */
  | { kind: "playing" }
  | { kind: "other" };

type Open = { x: number; y: number; songs: Track[]; place: SongPlace };

let show: (o: Open | null) => void = () => {};

/** Open the song menu at the pointer (or under a button). */
export function openSongMenu(e: { clientX: number; clientY: number; preventDefault?: () => void; stopPropagation?: () => void }, songs: Track[], place: SongPlace) {
  e.preventDefault?.();
  e.stopPropagation?.();
  const usable = songs.filter((t) => !t.error);
  if (!songs.length) return;
  show({ x: e.clientX, y: e.clientY, songs: usable.length ? usable : songs, place });
}

/** Makes the songs ready for Song mode without playing them, or takes them off the list again. */
function PrepareItem({ songs, act }: { songs: Track[]; act: (f: () => void) => () => void }) {
  const prepared = useStore((s) => s.prepared);
  const s = useStore((s) => s.prepare);
  const waiting = new Set(s?.active ? s.waiting : []);
  // The running one may be for the player and not on the list.
  const onList = !!s?.active && s.total - s.done - s.waiting.length > 0;
  const missing = songs.filter((t) => !prepared[t.path]);
  const todo = missing.filter((t) => !waiting.has(t.path) && t.path !== s?.running);
  const listed = missing.filter((t) => waiting.has(t.path) || (onList && t.path === s?.running));
  if (todo.length)
    return (
      <button
        title={tx("Prepares in the background. You can keep listening.")}
        onClick={act(() => {
          prepareSongs(todo.map((t) => t.id));
          if (getState().model?.installed) toast(todo.length === 1 ? tx("Preparing {title} in the background", { title: todo[0].title }) : txn(todo.length, "Preparing {n} song in the background", "Preparing {n} songs in the background"));
        })}
      >
        <IconBolt />
        {songs.length === 1 ? tx("Prepare for Song mode") : todo.length === songs.length ? txn(todo.length, "Prepare {n} song for Song mode", "Prepare {n} songs for Song mode") : txn(todo.length, "Prepare {n} more for Song mode", "Prepare {n} more for Song mode")}
      </button>
    );
  if (listed.length)
    return (
      <button onClick={act(() => api.prepareSkip(listed.map((t) => t.id)))}>
        <IconX />{tx("Stop preparing for Song mode")}</button>
    );
  return (
    <button disabled>
      {missing.length ? <IconBolt /> : <IconCheck />}
      {missing.length ? tx("Preparing for Song mode") : tx("Ready for Song mode")}
    </button>
  );
}

/** Deletes what was prepared for the songs. */
function UnprepareItem({ songs, act }: { songs: Track[]; act: (f: () => void) => () => void }) {
  const prepared = useStore((s) => s.prepared);
  const done = songs.filter((t) => prepared[t.path]);
  if (!done.length) return null;
  return (
    <button
      title={tx("The songs and their lyrics stay.")}
      onClick={act(async () => {
        const text = tx("The songs and their lyrics stay. They have to be prepared again before Song mode works for them.");
        if (done.length > 1 && !(await askConfirm({ title: tx("Delete prepared data?"), text, yes: tx("Delete"), danger: true }))) return;
        try {
          toast(tx("Freed {size}", { size: size(await api.unprepare(done.map((t) => t.id))) }));
          await loadPrepared();
        } catch (e) {
          toast(fromRust(e), "error");
        }
      })}
    >
      <IconTrash />{tx("Delete prepared data")}</button>
  );
}

/** Mounted once, in the app. */
export function SongMenuHost() {
  const [open, setOpen] = useState<Open | null>(null);
  show = setOpen;
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const [sub, setSub] = useState(false);
  const subRef = useRef<HTMLDivElement>(null);
  const lists = useStore((s) => s.playlists);
  const library = useStore((s) => s.library);

  useEffect(() => {
    if (open) setSub(false);
  }, [open]);
  useDismiss(!!open, () => setOpen(null), [ref], true);

  // Keep the menu on screen.
  useLayoutEffect(() => {
    if (!open || !ref.current) return setPos(null);
    const r = ref.current.getBoundingClientRect();
    // It opens towards the end of the line.
    const left = rtl ? Math.max(8, open.x - r.width) : Math.min(open.x, window.innerWidth - r.width - 8);
    const top = open.y + r.height > window.innerHeight - 8 ? Math.max(8, open.y - r.height) : open.y;
    setPos({ left, top });
  }, [open]);

  // The list of playlists goes to the other side when there's no room, and up when it's long.
  useLayoutEffect(() => {
    const el = subRef.current;
    if (!sub || !el) return;
    const r = el.getBoundingClientRect();
    if (rtl ? r.left < 8 : r.right > window.innerWidth - 8) el.classList.add("other-side");
    const over = r.bottom - (window.innerHeight - 8);
    if (over > 0) el.style.marginTop = `${-Math.min(over, r.top - 8)}px`;
  }, [sub]);

  if (!open) return null;
  const { songs, place } = open;
  const one = songs.length === 1 ? songs[0] : null;
  const ok = songs.filter((t) => !t.error);
  const ids = ok.map((t) => t.id);
  const name = one ? `“${one.title}”` : txn(songs.length, "{n} song", "{n} songs");
  const allFav = ok.length > 0 && ok.every((t) => isFav(t.id));
  const close = () => setOpen(null);
  const act = (f: () => void) => () => {
    close();
    f();
  };

  const removeItem = () => {
    if (place.kind === "playlist" || place.kind === "smart")
      return (
        <button onClick={act(() => (place.kind === "smart" ? removeSongs(place.list, place.ids) : removeIndexes(place.list, place.indexes)))}>
          <IconListMinus />
          <span className="ellipsis">{tx("Remove from {name}", { name: place.list.name })}</span>
        </button>
      );
    if (place.kind === "queue")
      return (
        <button onClick={act(() => api.queueRemove(place.index))}>
          <IconListMinus />{tx("Remove from the queue")}</button>
      );
    if (place.kind === "library")
      return (
        <button
          className="danger"
          onClick={act(async () => {
            const sure =
              songs.length === 1 ||
              (await askConfirm({
                title: txn(songs.length, "Remove {n} song from the library?", "Remove {n} songs from the library?"),
                text: isMac ? tx("The files stay on your Mac. Playlists keep them as missing songs.") : tx("The files stay on your computer. Playlists keep them as missing songs."),
                yes: tx("Remove"),
                danger: true,
              }));
            if (!sure) return;
            await api.libraryRemove(songs.map((t) => t.id));
            toast(one ? tx("Removed {title} from the library", { title: one.title }) : txn(songs.length, "Removed {n} song from the library", "Removed {n} songs from the library"));
          })}
        >
          <IconTrash />{tx("Remove from the library…")}</button>
      );
    return null;
  };

  return createPortal(
    <div
      ref={ref}
      className="menu song-menu"
      role="menu"
      style={{ left: pos?.left ?? open.x, top: pos?.top ?? open.y, visibility: pos ? "visible" : "hidden" }}
      onContextMenu={(e) => e.preventDefault()}
    >
      <div dir="auto" className="menu-label ellipsis">{name}</div>
      {ok.length > 0 && (
        <>
          {place.kind !== "playing" && (
            <button onClick={act(() => playTrack(ok[0], ok))}>
              <IconPlay />{tx("Play")}</button>
          )}
          <button onClick={act(() => (api.queueAdd(ids), toast(one ? tx("{title} plays next", { title: one.title }) : txn(ok.length, "{n} song plays next", "{n} songs play next"))))}>
            <IconPlayNext />{tx("Play next")}</button>
          <button onClick={act(() => (api.queueAddEnd(ids), toast(one ? tx("Added {title} to the queue", { title: one.title }) : txn(ok.length, "Added {n} song to the queue", "Added {n} songs to the queue"))))}>
            <IconQueue />{tx("Add to the queue")}</button>
          {one && !one.error && (
            <button
              disabled={!canFindAlike(one)}
              title={canFindAlike(one) ? undefined : tx("Play this song once first")}
              onClick={act(() => {
                const like = closest(one, library, getState().player?.track?.id);
                if (!like) return toast(tx("No similar song yet. Play more songs first, so PalmSong can compare them."));
                api.playNow(like.id);
                toast(tx("{title} is the closest to {other}", { title: like.title, other: one.title }));
              })}
            >
              <IconSimilar />{tx("Play a similar song")}</button>
          )}
          {one && !one.error && canFindAlike(one) && (
            <button
              onClick={act(() => draftSmart(tx("Like {title}", { title: one.title }), { rules: [{ on: "like", any: [one.id], max: CLOSE.around }], order: "closest", limit: { n: 25 } }))}
            >
              <IconSpark />{tx("Playlist that feels like this")}</button>
          )}
          <i className="menu-sep" />
          <PrepareItem songs={ok} act={act} />
          <UnprepareItem songs={ok} act={act} />
          <i className="menu-sep" />
          <div className="song-menu-sub" onMouseEnter={() => setSub(true)} onMouseLeave={() => setSub(false)}>
            <button onClick={() => setSub(!sub)} aria-expanded={sub}>
              <IconList />{tx("Add to a playlist")}{" "}<span className="menu-more">›</span>
            </button>
            {sub && (
              <div ref={subRef} className="menu song-menu-list">
                {lists.map((p) => (
                  <button key={p.id} onClick={act(() => addToPlaylist(p, ok))}>
                    {p.smart ? <IconSpark /> : <IconNote />}
                    <span dir="auto" className="ellipsis">{p.name}</span>
                  </button>
                ))}
                {lists.length > 0 && <i className="menu-sep" />}
                <button
                  onClick={act(() => {
                    const p = createPlaylist(ok);
                    setState({ view: "playlists", playlistOpen: p.id });
                  })}
                >
                  <IconPlus />{tx("New playlist…")}</button>
              </div>
            )}
          </div>
          <button onClick={act(() => setFav(ids, !allFav))}>
            <IconHeart filled={allFav} />
            {allFav ? tx("Remove from Favourites") : tx("Add to Favourites")}
          </button>
        </>
      )}
      {one && (one.album || one.artist) && <i className="menu-sep" />}
      {one?.album && (
        <button onClick={act(() => setState({ view: "library", libraryAt: { tab: "album", key: albumKey(one) } }))}>
          <IconAlbum />{tx("Go to the album")}</button>
      )}
      {one?.artist &&
        splitArtists(one.artist).map((name, _, all) => (
          <button key={name} onClick={act(() => setState({ view: "library", libraryAt: { tab: "artist", name } }))}>
            <IconPerson />
            {all.length > 1 ? tx("Go to {name}", { name }) : tx("Go to the artist")}
          </button>
        ))}
      {one && (
        <button onClick={act(() => api.revealFile(one.path).catch((e) => toast(fromRust(e), "error")))}>
          <IconFolder />{isMac ? tx("Show in Finder") : os === "windows" ? tx("Show in File Explorer") : tx("Show in the file manager")}</button>
      )}
      {ok.length === 1 && (
        <button onClick={act(() => shareLyric(ok[0]))}>
          <IconShare />{tx("Share a lyric…")}</button>
      )}
      {ok.length > 0 && (
        <button onClick={act(() => editDetails(ok))}>
          <IconPencil />{tx("Edit details…")}</button>
      )}
      {place.kind !== "other" && place.kind !== "playing" && <i className="menu-sep" />}
      {removeItem()}
    </div>,
    document.body,
  );
}
