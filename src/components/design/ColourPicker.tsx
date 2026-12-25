// Picks any colour: a field for how strong and bright it is, a strip for its hue, and its code.
import { useEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react";
import { fromHex, fromHsv, toHex, toHsv, type Hsv } from "../../lib/colour";
import { percent, tx } from "../../i18n";

const clamp = (v: number) => Math.min(1, Math.max(0, v));

/** Follows the pointer over an element while it's held: where it is, 0..1 across and down. */
function drag(to: (x: number, y: number) => void) {
  const at = (e: PointerEvent<HTMLElement>) => {
    const r = e.currentTarget.getBoundingClientRect();
    to(clamp((e.clientX - r.left) / r.width), clamp((e.clientY - r.top) / r.height));
  };
  return {
    onPointerDown: (e: PointerEvent<HTMLElement>) => {
      e.currentTarget.setPointerCapture(e.pointerId);
      at(e);
    },
    onPointerMove: (e: PointerEvent<HTMLElement>) => e.currentTarget.hasPointerCapture(e.pointerId) && at(e),
  };
}

/** Arrow keys as steps across and down. */
function keys(to: (dx: number, dy: number) => void) {
  return (e: KeyboardEvent) => {
    const step = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, -1], ArrowDown: [0, 1] }[e.key];
    if (!step || e.metaKey || e.ctrlKey) return;
    e.preventDefault();
    to(step[0] * (e.shiftKey ? 5 : 1), step[1] * (e.shiftKey ? 5 : 1));
  };
}

export function ColourPicker({ name, value, onChange }: { name: string; value: string; onChange: (hex: string) => void }) {
  // Its own copy: greys have no hue of their own, so the strip would jump.
  const [hsv, setHsv] = useState<Hsv>(() => toHsv(fromHex(value) ?? [0, 0, 0]));
  const [text, setText] = useState(value);
  const sent = useRef(value);
  useEffect(() => {
    if (value === sent.current) return;
    sent.current = value;
    setText(value);
    setHsv(toHsv(fromHex(value) ?? [0, 0, 0]));
  }, [value]);
  const set = (next: Hsv) => {
    setHsv(next);
    const hex = toHex(fromHsv(next));
    setText(hex);
    sent.current = hex;
    onChange(hex);
  };
  const [h, s, v] = hsv;
  const hue = toHex(fromHsv([h, 1, 1]));
  return (
    <div className="colour-picker">
      <div
        className="colour-picker-field"
        style={{ background: `linear-gradient(to top, #000, transparent), linear-gradient(to right, #fff, ${hue})` }}
        role="slider"
        tabIndex={0}
        aria-label={tx("{name}: how strong and how bright", { name })}
        aria-valuenow={Math.round(v * 100)}
        aria-valuetext={tx("{strong} strong, {bright} bright", { strong: percent(s), bright: percent(v) })}
        {...drag((x, y) => set([h, x, 1 - y]))}
        onKeyDown={keys((dx, dy) => set([h, clamp(s + dx / 50), clamp(v - dy / 50)]))}
      >
        <i style={{ left: `${s * 100}%`, top: `${(1 - v) * 100}%`, background: toHex(fromHsv(hsv)) }} />
      </div>
      <div
        className="colour-picker-hue"
        role="slider"
        tabIndex={0}
        aria-label={tx("{name}: hue", { name })}
        aria-valuemin={0}
        aria-valuemax={360}
        aria-valuenow={Math.round(h * 360)}
        {...drag((x) => set([Math.min(x, 0.9999), s, v]))}
        onKeyDown={keys((dx, dy) => set([(h + (dx - dy) / 120 + 1) % 1, s, v]))}
      >
        <i style={{ left: `${h * 100}%`, background: hue }} />
      </div>
      <input
        className="search colour-picker-code"
        aria-label={tx("{name}: colour code", { name })}
        spellCheck={false}
        value={text}
        maxLength={7}
        onChange={(e) => {
          setText(e.target.value);
          const c = fromHex(e.target.value);
          if (!c) return;
          setHsv(toHsv(c));
          sent.current = toHex(c);
          onChange(sent.current);
        }}
        onBlur={() => setText(sent.current)}
      />
    </div>
  );
}
