// The four lanes of the game, with the controller button and the key that
// play each. Clicking one waits for the new button or key; one already used
// by another lane changes places with it.
import { useEffect, useRef, useState } from "react";
import { meters, updateSettings, useStore } from "../../lib/store";
import { useDismiss, useFrame } from "../Controls";
import { ButtonCap, DEFAULT_KEYS, DEFAULT_PAD, LANES, PAD, RESERVED_KEYS, keyName, padPressed, useBindings, useLooks, type PadButton } from "./buttons";

/** True while waiting for a controller button, so that the button isn't
 * also taken as a choice on the page. */
export const choosing = { pad: false };

type Waiting = { lane: number; what: "pad" | "key" } | null;

function save(pad: PadButton[], keys: string[]) {
  updateSettings((s) => ({ ...s, game: { ...s.game, buttons: pad, keys } }));
}

/** `list` with `value` at `lane`; a lane that had it gets the old one. */
function put<T>(list: T[], lane: number, value: T): T[] {
  const next = [...list];
  const other = next.indexOf(value);
  if (other >= 0 && other !== lane) next[other] = next[lane];
  next[lane] = value;
  return next;
}

export function LaneBindings() {
  const { pad, keys } = useBindings();
  const looks = useLooks();
  const connected = useStore((s) => !!s.device?.connected);
  const [waiting, setWaiting] = useState<Waiting>(null);
  const before = useRef(meters.raw.buttons ?? 0);
  const root = useRef<HTMLDivElement>(null);
  useDismiss(!!waiting, () => setWaiting(null), [root]);

  useEffect(() => {
    choosing.pad = waiting?.what === "pad";
    before.current = meters.raw.buttons ?? 0;
    return () => {
      choosing.pad = false;
    };
  }, [waiting]);

  // The next button pressed on the controller.
  useFrame(() => {
    if (waiting?.what !== "pad") return;
    const now = meters.raw.buttons ?? 0;
    const b = padPressed(now, before.current);
    before.current = now;
    if (!b) return;
    save(put(pad, waiting.lane, b), keys);
    setWaiting(null);
  });

  // The next key.
  useEffect(() => {
    if (waiting?.what !== "key") return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      if (e.code === "Escape") return setWaiting(null);
      if (RESERVED_KEYS.has(e.code) || !e.code) return;
      save(pad, put(keys, waiting.lane, e.code));
      setWaiting(null);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, [waiting, pad, keys]);

  const changed = pad.some((b, i) => b !== DEFAULT_PAD[i]) || keys.some((k, i) => k !== DEFAULT_KEYS[i]);
  const is = (lane: number, what: "pad" | "key") => waiting?.lane === lane && waiting.what === what;
  return (
    <div className="play-buttons" ref={root}>
      {LANES.map((l, i) => (
        <div key={l.part} className="lane-binding">
          <ButtonCap lane={i} look={looks[i]} size={74} />
          <span className="stage-label">{l.part}</span>
          <div className="lane-keys">
            <button className={`bind-chip ${is(i, "pad") ? "waiting" : ""}`} onClick={() => setWaiting(is(i, "pad") ? null : { lane: i, what: "pad" })} title={`Controller button for ${l.part}`} aria-label={`Controller button for ${l.part}: ${PAD[pad[i]].label}`}>
              {is(i, "pad") ? (connected ? "Press one" : "Connect it") : PAD[pad[i]].label}
            </button>
            <button className={`bind-chip ${is(i, "key") ? "waiting" : ""}`} onClick={() => setWaiting(is(i, "key") ? null : { lane: i, what: "key" })} title={`Key for ${l.part}`} aria-label={`Key for ${l.part}: ${keyName(keys[i])}`}>
              {is(i, "key") ? "Press a key" : <kbd>{keyName(keys[i])}</kbd>}
            </button>
          </div>
        </div>
      ))}
      <div className="faint play-buttons-foot">
        <span>Where no drums play, all four follow the tune, from low to high. Click a button or key to change it.</span>
        {changed && (
          <button className="btn small" onClick={() => save(DEFAULT_PAD, DEFAULT_KEYS)}>
            Reset
          </button>
        )}
      </div>
    </div>
  );
}
