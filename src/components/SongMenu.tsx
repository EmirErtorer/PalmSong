// The menu for songs: right-click a song (or a selection of songs) anywhere,
// or use its "…" button. One place for every song action.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useDismiss } from "./Controls";
import { createPortal } from "react-dom";
import { api } from "../lib/api";
import { albumKey, isFav, setFav, splitArtists } from "../lib/music";
import { addToPlaylist, createPlaylist, removeIndexes } from "../lib/playlists";
import { askConfirm, getState, playTrack, prepareSongs, setState, toast, useStore } from "../lib/store";
import type { Playlist, Track } from "../lib/types";
import { isMac, os, yourComputer } from "../lib/os";
import { shareLyric } from "./ShareCard";
import { editDetails } from "./EditDetails";
import { canFindAlike, closest } from "../lib/alike";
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
} from "./Icons";

/** Where the songs came from, for the "remove" item. */
export type SongPlace =
  | { kind: "library" }
  | { kind: "playlist"; list: Playlist; indexes: number[] }
  | { kind: "queue"; index: number }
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
        title={"Prepares in the background. You can keep listening."}
        onClick={act(() => {
          prepareSongs(todo.map((t) => t.id));
          if (getState().model?.installed) toast(todo.length === 1 ? `Preparing ${todo[0].title} in the background` : `Preparing ${todo.length} songs in the background`);
        })}
      >
        <IconBolt />
        {songs.length === 1 ? "Prepare for Song mode" : todo.length === songs.length ? `Prepare ${todo.length} songs for Song mode` : `Prepare ${todo.length} more for Song mode`}
      </button>
    );
  if (listed.length)
    return (
      <button onClick={act(() => api.prepareSkip(listed.map((t) => t.id)))}>
        <IconX />
        Stop preparing for Song mode
      </button>
    );
  return (
    <button disabled>
      {missing.length ? <IconBolt /> : <IconCheck />}
      {missing.length ? "Preparing for Song mode" : "Ready for Song mode"}
    </button>
  );
}

/** Mounted once, in the app. */
export function SongMenuHost() {
  const [open, setOpen] = useState<Open | null>(null);
  show = setOpen;
  const ref = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; top: number } | null>(null);
  const [sub, setSub] = useState(false);
  const lists = useStore((s) => s.playlists).filter((p) => !p.smart);
  const library = useStore((s) => s.library);

  useEffect(() => {
    if (open) setSub(false);
  }, [open]);
  useDismiss(!!open, () => setOpen(null), [ref], true);

  // Keep the menu on screen.
  useLayoutEffect(() => {
    if (!open || !ref.current) return setPos(null);
    const r = ref.current.getBoundingClientRect();
    const left = Math.min(open.x, window.innerWidth - r.width - 8);
    const top = open.y + r.height > window.innerHeight - 8 ? Math.max(8, open.y - r.height) : open.y;
    setPos({ left, top });
  }, [open]);

  if (!open) return null;
  const { songs, place } = open;
  const one = songs.length === 1 ? songs[0] : null;
  const ok = songs.filter((t) => !t.error);
  const ids = ok.map((t) => t.id);
  const name = one ? `“${one.title}”` : `${songs.length} songs`;
  const allFav = ok.length > 0 && ok.every((t) => isFav(t.id));
  const close = () => setOpen(null);
  const act = (f: () => void) => () => {
    close();
    f();
  };

  const removeItem = () => {
    if (place.kind === "playlist")
      return (
        <button onClick={act(() => removeIndexes(place.list, place.indexes))}>
          <IconListMinus />
          <span className="ellipsis">Remove from {place.list.name}</span>
        </button>
      );
    if (place.kind === "queue")
      return (
        <button onClick={act(() => api.queueRemove(place.index))}>
          <IconListMinus />
          Remove from the queue
        </button>
      );
    if (place.kind === "library")
      return (
        <button
          className="danger"
          onClick={act(async () => {
            const sure =
              songs.length === 1 ||
              (await askConfirm({
                title: `Remove ${songs.length} songs from the library?`,
                text: `The files stay on ${yourComputer}. Playlists keep them as missing songs.`,
                yes: "Remove",
                danger: true,
              }));
            if (!sure) return;
            await api.libraryRemove(songs.map((t) => t.id));
            toast(one ? `Removed ${one.title} from the library` : `Removed ${songs.length} songs from the library`);
          })}
        >
          <IconTrash />
          Remove from the library…
        </button>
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
      <div className="menu-label ellipsis">{name}</div>
      {ok.length > 0 && (
        <>
          <button onClick={act(() => playTrack(ok[0], ok))}>
            <IconPlay />
            Play
          </button>
          <button onClick={act(() => (api.queueAdd(ids), toast(one ? `${one.title} plays next` : `${ok.length} songs play next`)))}>
            <IconPlayNext />
            Play next
          </button>
          <button onClick={act(() => (api.queueAddEnd(ids), toast(one ? `Added ${one.title} to the queue` : `Added ${ok.length} songs to the queue`)))}>
            <IconQueue />
            Add to the queue
          </button>
          {one && !one.error && (
            <button
              disabled={!canFindAlike(one)}
              title={canFindAlike(one) ? undefined : "Play this song once first"}
              onClick={act(() => {
                const like = closest(one, library, getState().player?.track?.id);
                if (!like) return toast("No similar song yet. Play more songs first, so PalmSong can compare them.");
                api.playNow(like.id);
                toast(`${like.title} is the closest to ${one.title}`);
              })}
            >
              <IconSimilar />
              Play a similar song
            </button>
          )}
          <i className="menu-sep" />
          <PrepareItem songs={ok} act={act} />
          <i className="menu-sep" />
          <div className="song-menu-sub" onMouseEnter={() => setSub(true)} onMouseLeave={() => setSub(false)}>
            <button onClick={() => setSub(!sub)} aria-expanded={sub}>
              <IconList />
              Add to a playlist <span className="menu-more">›</span>
            </button>
            {sub && (
              <div className="menu song-menu-list">
                {lists.map((p) => (
                  <button key={p.id} onClick={act(() => addToPlaylist(p, ok))}>
                    <IconNote />
                    <span className="ellipsis">{p.name}</span>
                  </button>
                ))}
                {lists.length > 0 && <i className="menu-sep" />}
                <button
                  onClick={act(() => {
                    const p = createPlaylist(ok);
                    setState({ view: "playlists", playlistOpen: p.id });
                  })}
                >
                  <IconPlus />
                  New playlist…
                </button>
              </div>
            )}
          </div>
          <button onClick={act(() => setFav(ids, !allFav))}>
            <IconHeart filled={allFav} />
            {allFav ? "Remove from Favourites" : "Add to Favourites"}
          </button>
        </>
      )}
      {one && (one.album || one.artist) && <i className="menu-sep" />}
      {one?.album && (
        <button onClick={act(() => setState({ view: "library", libraryAt: { tab: "album", key: albumKey(one) } }))}>
          <IconAlbum />
          Go to the album
        </button>
      )}
      {one?.artist &&
        splitArtists(one.artist).map((name, _, all) => (
          <button key={name} onClick={act(() => setState({ view: "library", libraryAt: { tab: "artist", name } }))}>
            <IconPerson />
            {all.length > 1 ? `Go to ${name}` : "Go to the artist"}
          </button>
        ))}
      {one && (
        <button onClick={act(() => api.revealFile(one.path).catch((e) => toast(String(e), "error")))}>
          <IconFolder />
          Show in {isMac ? "Finder" : os === "windows" ? "File Explorer" : "the file manager"}
        </button>
      )}
      {ok.length === 1 && (
        <button onClick={act(() => shareLyric(ok[0]))}>
          <IconShare />
          Share a lyric…
        </button>
      )}
      {ok.length > 0 && (
        <button onClick={act(() => editDetails(ok))}>
          <IconPencil />
          Edit details…
        </button>
      )}
      {place.kind !== "other" && <i className="menu-sep" />}
      {removeItem()}
    </div>,
    document.body,
  );
}
