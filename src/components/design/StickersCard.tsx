// The sticker tray: ready-made ones, one's own pictures, and what's on the controller.
import { useEffect, useRef, useState, type PointerEvent } from "react";
import { api } from "../../lib/api";
import { MOST, dropPicture, keepPicture, lookOn, looksOf, newId, type Sticker } from "../../lib/looks";
import { READY_MADE, artName, artUrl, trimPicture } from "../../lib/stickerArt";
import { toast, useStore } from "../../lib/store";
import type { Editor } from "../controller/editor";
import { RowButton, clickable } from "../Controls";
import { IconPlus, IconX } from "../Icons";
import { pickStickers } from "../PlaylistCover";

/** How big a sticker starts (mm). */
const SIZE = 26;

const fresh = (art: string): Omit<Sticker, "side" | "x" | "z"> => ({ id: newId(), art, size: SIZE, turn: 0, cut: "cut", border: true });

const full = () => lookOn().stickers.length >= MOST;
const sayFull = () => toast(`${MOST} stickers fit on one look. Take one off to add another.`);

/** Makes stickers of pictures and puts them on, the first at `at`. */
export async function addPictures(editor: Editor | null, pictures: (() => Promise<Blob>)[], at?: { clientX: number; clientY: number }) {
  for (const [i, read] of pictures.entries()) {
    try {
      const name = await api.stickerSave(await trimPicture(await read()));
      keepPicture(name);
      if (full()) {
        sayFull();
        return;
      }
      editor?.add(fresh(name), i ? undefined : at);
    } catch (e) {
      toast(e instanceof Error ? e.message : String(e), "error");
    }
  }
}

export const readFile = (path: string) => async () => new Blob([await api.pictureRead(path)]);

/** Far enough that it's a drag and not a click (px). */
const SLACK = 5;

function Tile({ art, editor }: { art: string; editor: Editor | null }) {
  const from = useRef<{ x: number; y: number } | null>(null);
  const carried = useRef(false);
  const [gone, setGone] = useState(false);
  const name = artName(art);
  const move = (e: PointerEvent) => {
    const p = from.current;
    if (!p || Math.hypot(e.clientX - p.x, e.clientY - p.y) < SLACK) return;
    from.current = null;
    carried.current = true;
    if (full()) return sayFull();
    editor?.carry(fresh(art));
  };
  const put = () => {
    // The end of carrying it is a click too.
    if (carried.current) return;
    if (full()) return sayFull();
    editor?.add(fresh(art));
  };
  return (
    <div
      {...clickable(put)}
      className="tile"
      aria-label={`Add ${name}`}
      title={`${name}: click, or drag it onto the controller`}
      onPointerDown={(e) => {
        carried.current = false;
        if (e.button !== 0) return;
        if (e.currentTarget.hasPointerCapture(e.pointerId)) e.currentTarget.releasePointerCapture(e.pointerId);
        from.current = { x: e.clientX, y: e.clientY };
      }}
      onPointerMove={move}
      onPointerLeave={move}
      onPointerUp={() => (from.current = null)}
    >
      {gone ? <span className="faint">?</span> : <img src={artUrl(art)} alt="" draggable={false} decoding="async" onError={() => setGone(true)} />}
      {!READY_MADE.includes(art) && (
        <RowButton className="tile-x" title="Take it out of the tray" onClick={() => dropPicture(art)}>
          <IconX />
        </RowButton>
      )}
    </div>
  );
}

export function StickersCard({ editor, picked }: { editor: Editor | null; picked: string | null }) {
  const look = useStore(lookOn);
  const pictures = useStore((s) => looksOf(s).pictures);
  const [busy, setBusy] = useState(false);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => void (alive.current = false);
  }, []);
  const choose = async () => {
    const files = await pickStickers();
    if (!files.length || !alive.current) return;
    setBusy(true);
    await addPictures(editor, files.map(readFile));
    if (alive.current) setBusy(false);
  };
  const on = look.stickers;
  return (
    <div className="card">
      <div className="card-head">
        <h3>Stickers</h3>
        {on.length > 0 && (
          <span className="faint tabular">
            {on.length} of {MOST}
          </span>
        )}
      </div>
      <div className={`tiles ${editor ? "" : "off"}`} inert={!editor}>
        {READY_MADE.map((art) => (
          <Tile key={art} art={art} editor={editor} />
        ))}
        {pictures.map((art) => (
          <Tile key={art} art={art} editor={editor} />
        ))}
        <button className="tile add" onClick={choose} disabled={busy} title="Make a sticker of a picture: PNG, JPEG or WebP">
          <IconPlus />
        </button>
      </div>
      <div className="faint stickers-about">
        {on.length ? "On the controller, the top one first. Click one to change it." : "Click one or drag it onto the controller. Your own pictures work too: choose, drop or paste them."}
      </div>
      {on.length > 0 && (
        <div className="stuck">
          {[...on].reverse().map((s) => (
            <button key={s.id} className={s.id === picked ? "on" : ""} aria-pressed={s.id === picked} title={`${artName(s.art)}, on the ${s.side}`} aria-label={`${artName(s.art)}, on the ${s.side}`} onClick={() => editor?.pick(s.id, true)}>
              <img src={artUrl(s.art)} alt="" draggable={false} onError={(e) => (e.currentTarget.style.visibility = "hidden")} />
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
