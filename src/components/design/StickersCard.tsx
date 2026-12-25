// The sticker tray: ready-made ones, one's own pictures, and what's on the controller.
import { useRef, useState, useSyncExternalStore, type PointerEvent } from "react";
import { api } from "../../lib/api";
import { MOST, TRAY, dropPicture, keepPicture, lookOn, looksOf, newId, type Sticker } from "../../lib/looks";
import { READY_MADE, YUZSUZ_ART, artName, artUrl, isReadyMade, isYuzsuz, trimPicture } from "../../lib/stickerArt";
import { toast, useStore } from "../../lib/store";
import type { Editor } from "../controller/editor";
import { RowButton, clickable } from "../Controls";
import { IconChevron, IconCrown, IconPlus, IconX } from "../Icons";
import { pickStickers } from "../PlaylistCover";
import { fromRust, tx, txn } from "../../i18n";

/** How big a sticker starts (mm). */
const SIZE = 26;
/** Yüzsüz starts bigger than the rest. */
const QUEEN_SIZE = 36;

const fresh = (art: string): Omit<Sticker, "side" | "x" | "z"> => ({ id: newId(), art, size: isYuzsuz(art) ? QUEEN_SIZE : SIZE, turn: 0, cut: "cut", border: true });

const full = () => lookOn().stickers.length >= MOST;
const sayFull = () => toast(tx("{n} stickers fit on one look. Take one off to add another.", { n: MOST }));

/** How far adding pictures is, and the batches waiting for their turn. */
let adding: { done: number; of: number } | null = null;
let line: Promise<void> = Promise.resolve();
const watching = new Set<() => void>();
const setAdding = (now: typeof adding) => {
  adding = now;
  watching.forEach((f) => f());
};
const useAdding = () =>
  useSyncExternalStore(
    (f) => {
      watching.add(f);
      return () => void watching.delete(f);
    },
    () => adding,
  );

/** Makes stickers of pictures. One goes on the controller too, at `at`; several only join the tray. */
export function addPictures(editor: Editor | null, pictures: (() => Promise<Blob>)[], at?: { clientX: number; clientY: number }) {
  if (!pictures.length) return;
  setAdding({ done: adding?.done ?? 0, of: (adding?.of ?? 0) + pictures.length });
  line = line.then(() => addBatch(editor, pictures, at)).finally(() => {
    if (adding && adding.done >= adding.of) setAdding(null);
  });
}

async function addBatch(editor: Editor | null, pictures: (() => Promise<Blob>)[], at?: { clientX: number; clientY: number }) {
  const one = pictures.length === 1;
  const step = (n = 1) => adding && setAdding({ ...adding, done: adding.done + n });
  let added = 0;
  let failed = 0;
  let left = 0;
  for (const [i, read] of pictures.entries()) {
    if (looksOf().pictures.length >= TRAY) {
      left = pictures.length - i;
      step(left);
      break;
    }
    try {
      const name = await api.stickerSave(await trimPicture(await read()));
      keepPicture(name);
      added++;
      if (one && full()) toast(tx("It's in the tray. {n} stickers fit on one look, so take one off to put it on.", { n: MOST }));
      else if (one) editor?.add(fresh(name), at);
    } catch (e) {
      failed++;
      if (one) toast(fromRust(e), "error");
    }
    step();
  }
  if (one && !left) return;
  const said = [
    added && txn(added, "Added {n} picture to the tray.", "Added {n} pictures to the tray."),
    failed && txn(failed, "{n} couldn't be read.", "{n} couldn't be read."),
    left && tx("The tray holds {n} of your pictures. Take some out to add more.", { n: TRAY }),
  ];
  toast(said.filter(Boolean).join(" "), added ? undefined : "error");
}

export const readFile = (path: string) => async () => new Blob([await api.pictureRead(path)]);

/** Far enough that it's a drag and not a click (px). */
const SLACK = 5;

function Tile({ art, editor, wide }: { art: string; editor: Editor | null; wide?: number }) {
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
      className={wide ? "tile yuzsuz" : "tile"}
      style={wide ? { flexGrow: wide, aspectRatio: wide } : undefined}
      aria-label={tx("Add {name}", { name })}
      title={tx("{name}: click, or drag it onto the controller", { name })}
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
      {gone ? <span className="faint">?</span> : <img src={artUrl(art)} alt="" draggable={false} loading="lazy" decoding="async" onError={() => setGone(true)} />}
      {!isReadyMade(art) && (
        <RowButton className="tile-x" title={tx("Take it out of the tray")} onClick={() => dropPicture(art)}>
          <IconX />
        </RowButton>
      )}
    </div>
  );
}

/** One's own pictures the folded tray shows: with the + they fill its third row. */
const SHOWN = 5;

export function StickersCard({ editor, picked }: { editor: Editor | null; picked: string | null }) {
  const look = useStore(lookOn);
  const pictures = useStore((s) => looksOf(s).pictures);
  const busy = useAdding();
  const [all, setAll] = useState(false);
  const more = pictures.length > SHOWN;
  const open = all && more;
  const choose = async () => addPictures(editor, (await pickStickers()).map(readFile));
  const on = look.stickers;
  return (
    <div className="card">
      <div className="card-head">
        <h3>{tx("Stickers")}</h3>
        {on.length > 0 && (
          <span className="faint tabular">{tx("{n} of {most}", { n: on.length, most: MOST })}</span>
        )}
      </div>
      <div className={`queen ${editor ? "" : "off"}`} inert={!editor} role="group" aria-labelledby="queen-name">
        <div className="queen-name" id="queen-name">
          <IconCrown />{" "}{tx("Yüzsüz The Magnificent")}</div>
        <div className="queen-row">
          {YUZSUZ_ART.map(({ art, wide }) => (
            <Tile key={art} art={art} editor={editor} wide={wide} />
          ))}
        </div>
      </div>
      <div className={`tiles ${editor ? "" : "off"} ${open ? "open" : ""}`} inert={!editor}>
        {READY_MADE.map((art) => (
          <Tile key={art} art={art} editor={editor} />
        ))}
        <button className="tile add" onClick={choose} disabled={!!busy} title={tx("Make stickers of your pictures: PNG, JPEG or WebP")} aria-label={tx("Add your pictures")}>
          <IconPlus />
        </button>
        {(open ? pictures : pictures.slice(0, SHOWN)).map((art) => (
          <Tile key={art} art={art} editor={editor} />
        ))}
      </div>
      {busy && busy.of > 1 && (
        <div className="faint tabular stickers-about" role="status">{tx("Adding {n} of {total}", { n: Math.min(busy.done + 1, busy.of), total: busy.of })}</div>
      )}
      {more && (
        <button className="tiles-more" aria-expanded={open} onClick={() => setAll(!open)}>
          {open ? tx("Show fewer") : tx("Show all {n}", { n: READY_MADE.length + pictures.length })}
          <IconChevron className={open ? "up" : ""} />
        </button>
      )}
      <div className="faint stickers-about">
        {on.length ? tx("On the controller, the top one first. Click one to change it.") : tx("Click one or drag it onto the controller. Your own pictures work too: choose, drop or paste them.")}
      </div>
      {on.length > 0 && (
        <div className="stuck">
          {[...on].reverse().map((s) => (
            <button key={s.id} className={s.id === picked ? "on" : ""} aria-pressed={s.id === picked} title={s.side === "front" ? tx("{sticker}, on the front", { sticker: artName(s.art) }) : tx("{sticker}, on the back", { sticker: artName(s.art) })} aria-label={s.side === "front" ? tx("{sticker}, on the front", { sticker: artName(s.art) }) : tx("{sticker}, on the back", { sticker: artName(s.art) })} onClick={() => editor?.pick(s.id, true)}>
              <img src={artUrl(s.art)} alt="" draggable={false} onError={(e) => (e.currentTarget.style.visibility = "hidden")} />
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
