// What can be done with the sticker that's picked, under the controller.
import { BIGGEST, MOST, SMALLEST, changeLook, lookOn, newId, type Cut, type Sticker } from "../../lib/looks";
import { shortcut } from "../../lib/os";
import { artName } from "../../lib/stickerArt";
import { useStore } from "../../lib/store";
import type { Editor } from "../controller/editor";
import { Segmented, Slider, Toggle } from "../Controls";
import { IconCopy, IconLayerDown, IconLayerUp, IconSwap, IconTrash, IconX } from "../Icons";

/** Puts a sticker over or under all the others. */
function layer(id: string, top: boolean) {
  changeLook((l) => {
    const s = l.stickers.find((x) => x.id === id);
    const rest = l.stickers.filter((x) => x.id !== id);
    if (!s || l.stickers[top ? l.stickers.length - 1 : 0] === s) return l;
    return { ...l, stickers: top ? [...rest, s] : [s, ...rest] };
  });
}

export function takeOff(editor: Editor, id: string) {
  editor.pick(null);
  changeLook((l) => ({ ...l, stickers: l.stickers.filter((x) => x.id !== id) }));
}

export function copySticker(editor: Editor, s: Sticker) {
  if (lookOn().stickers.length >= MOST) return;
  const twin = { ...s, id: newId() };
  changeLook((l) => ({ ...l, stickers: [...l.stickers, twin] }));
  editor.pick(twin.id);
  // Beside it, towards the middle where there's room.
  editor.change({ x: s.x + (s.x > 0 ? -1 : 1) * s.size * 0.5, z: s.z });
}

export function StickerBar({ editor, s }: { editor: Editor; s: Sticker }) {
  const all = useStore(lookOn).stickers;
  const others = all.some((x) => x.id !== s.id && x.side === s.side);
  const side = s.side === "front" ? "back" : "front";
  const act = (f: () => void) => () => {
    editor.settle();
    f();
  };
  return (
    <div className="sticker-bar" role="group" aria-label={`${artName(s.art)} sticker`}>
      <div className="sticker-sliders">
        <Slider label="Size" value={s.size} min={SMALLEST} max={BIGGEST} step={0.5} format={(v) => `${Math.round(v)} mm`} onChange={(size) => editor.change({ size })} />
        <Slider label="Turn" value={s.turn} min={-180} max={180} step={1} format={(v) => `${Math.round(v)}°`} onChange={(turn) => editor.change({ turn })} />
      </div>
      <div className="row sticker-shape">
        <Segmented<Cut>
          id="sticker-cut"
          value={s.cut}
          options={[
            { value: "cut", label: "As it is" },
            { value: "rounded", label: "Rounded" },
            { value: "circle", label: "Circle" },
          ]}
          onChange={(cut) => editor.change({ cut })}
        />
        <span className="row sticker-border">
          Border <Toggle label="White border" on={s.border} onChange={(border) => editor.change({ border })} />
        </span>
        <span className="row sticker-acts">
          <button className="icon-btn" title="Over the others" disabled={!others} onClick={act(() => layer(s.id, true))}>
            <IconLayerUp />
          </button>
          <button className="icon-btn" title="Under the others" disabled={!others} onClick={act(() => layer(s.id, false))}>
            <IconLayerDown />
          </button>
          <button
            className="icon-btn"
            title={`Move it to the ${side}`}
            onClick={act(() => {
              editor.change({ side });
              editor.settle();
              editor.pick(s.id, true);
            })}
          >
            <IconSwap />
          </button>
          <button className="icon-btn" title={`Copy it (${shortcut("D")})`} disabled={all.length >= MOST} onClick={act(() => copySticker(editor, s))}>
            <IconCopy />
          </button>
          <button className="icon-btn" title="Take it off (Delete)" onClick={act(() => takeOff(editor, s.id))}>
            <IconTrash />
          </button>
          <button className="icon-btn" title="Done (Esc)" onClick={act(() => editor.pick(null))}>
            <IconX />
          </button>
        </span>
      </div>
    </div>
  );
}
