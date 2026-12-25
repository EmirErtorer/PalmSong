// A playlist's art: the cover chosen for it, else a mosaic of its songs'
// covers; and the menu that picks one.
import { useLayoutEffect, useRef, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api, coverUrl } from "../lib/api";
import { isBuiltIn, setPlaylistCover } from "../lib/playlists";
import { toast } from "../lib/store";
import type { Playlist, Track } from "../lib/types";
import { Cover, useDismiss } from "./Controls";
import { IconPencil } from "./Icons";
import { fromRust, tx } from "../i18n";

/** Picture types a cover can be made from (checked again after
 *  picking: the name alone doesn't make a file a picture). */
const PICTURES = ["jpg", "jpeg", "png"];
/** What a sticker can be made from. */
const STICKER_PICTURES = [...PICTURES, "webp"];

/** Asks for a picture on the computer. */
export async function pickPicture(): Promise<{ file: string } | null> {
  const file = await open({ multiple: false, filters: [{ name: tx("Pictures"), extensions: PICTURES }] });
  return typeof file === "string" ? { file } : null;
}


/** Whether a dropped file could be a cover. */
export const isPicture = (path: string) => PICTURES.some((x) => path.toLowerCase().endsWith(`.${x}`));
export const isSticker = (path: string) => STICKER_PICTURES.some((x) => path.toLowerCase().endsWith(`.${x}`));

/** Asks for pictures to make stickers of. */
export async function pickStickers(): Promise<string[]> {
  const files = await open({ multiple: true, filters: [{ name: tx("Pictures"), extensions: STICKER_PICTURES }] });
  return Array.isArray(files) ? files : typeof files === "string" ? [files] : [];
}

/** Takes the pictures dropped on the window while the Controller page is open. */
export const stickerDrop: { take: ((files: string[], at: { clientX: number; clientY: number }) => void) | null } = { take: null };

/** Up to four different covers of the songs, in a square. */
function Mosaic({ songs, size = 168 }: { songs: Track[]; size?: number }) {
  const covers = songCovers(songs, 4);
  if (covers.length < 4) return <Cover path={covers[0]} size={size} />;
  return (
    <div className="mosaic" style={{ width: size, height: size }}>
      {covers.map((c) => (
        <Cover key={c} path={c} small={size / 2} />
      ))}
    </div>
  );
}

/** The different covers among the songs, the first `max`. */
function songCovers(songs: Track[], max: number): string[] {
  const out: string[] = [];
  for (const t of songs) {
    if (t.cover && !out.includes(t.cover)) out.push(t.cover);
    if (out.length === max) break;
  }
  return out;
}

/** The list's own cover when it has one; the mosaic when it hasn't, or
 *  when the copy can't be shown (the system cleared the cache). */
export function PlaylistArt({ p, songs, size = 168 }: { p: Playlist; songs: Track[]; size?: number }) {
  const [failed, setFailed] = useState(false);
  useLayoutEffect(() => setFailed(false), [p.cover]);
  const url = coverUrl(p.cover);
  if (!url || failed) return <Mosaic songs={songs} size={size} />;
  return <img className="cover" style={{ width: size, height: size, borderRadius: "var(--radius-lg)" }} src={url} onError={() => setFailed(true)} draggable={false} alt="" />;
}

/** The button on a list's art that changes it: a picture from the
 *  computer, one of its songs' covers, or back to the mosaic. */
export function CoverChooser({ p, songs }: { p: Playlist; songs: Track[] }) {
  const [open_, setOpen] = useState<false | "menu" | "songs">(false);
  const [busy, setBusy] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useDismiss(!!open_, () => setOpen(false), [ref]);
  if (isBuiltIn(p)) return null;
  const covers = songs.flatMap((t) => (t.cover ? [{ cover: t.cover, t }] : [])).filter((x, i, all) => all.findIndex((y) => y.cover === x.cover) === i).slice(0, 24);
  const make = async (from: { file?: string; song?: string }) => {
    setOpen(false);
    setBusy(true);
    try {
      setPlaylistCover(p, await api.playlistCoverMake(from));
    } catch (e) {
      toast(fromRust(e), "error");
    } finally {
      setBusy(false);
    }
  };
  const pickFile = async () => {
    setOpen(false);
    const from = await pickPicture();
    if (from) make(from);
  };
  return (
    <div className="cover-chooser menu-wrap" ref={ref}>
      <button
        className={`cover-chooser-btn ${busy ? "busy" : ""}`}
        onClick={() => setOpen(open_ ? false : "menu")}
        title={tx("Change the cover")}
        aria-label={tx("Change the cover")}
        aria-expanded={!!open_}
        disabled={busy}
      >
        <IconPencil />
      </button>
      {open_ === "menu" && (
        <div className="menu">
          <div className="menu-label">{tx("Cover")}</div>
          <button onClick={pickFile}>{tx("Choose a picture…")}</button>
          <button disabled={!covers.length} onClick={() => setOpen("songs")} title={covers.length ? undefined : tx("None of its songs has cover art")}>{tx("Use a song's cover…")}</button>
          {p.cover && <button onClick={() => (setOpen(false), setPlaylistCover(p, null))}>{tx("Back to the mosaic")}</button>}
        </div>
      )}
      {open_ === "songs" && (
        <div className="menu cover-pick">
          <div className="menu-label">{tx("Use a song's cover")}</div>
          <div className="cover-pick-grid">
            {covers.map(({ cover, t }) => (
              <button key={cover} onClick={() => make({ song: t.id })} title={`${t.title}${t.artist ? ` · ${t.artist}` : ""}`}>
                <Cover path={cover} size={56} />
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
}
