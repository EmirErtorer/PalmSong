// The four lanes of the game and the button and key that play each. Click one to set it; one
// another lane already uses changes places.
import { useEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import { meters, updateSettings, useStore } from "../../lib/store";
import type { Parts } from "../../lib/game";
import { useDismiss } from "../Controls";
import { useFrame } from "../../lib/frames";
import { ButtonCap, DEFAULT_KEYS, DEFAULT_PAD, LANE_PARTS, PAD, RESERVED_KEYS, keyName, padPressed, useBindings, useLooks, type PadButton } from "./buttons";
import { tx, capsLang } from "../../i18n";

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

export function LaneBindings({ parts }: { parts: Parts }) {
  const { pad, keys } = useBindings();
  const looks = useLooks();
  const connected = useStore((s) => !!s.device?.connected);
  const [waiting, setWaiting] = useState<Waiting>(null);
  const before = useRef(meters.raw.buttons ?? 0);
  const root = useRef<HTMLDivElement>(null);
  useDismiss(!!waiting, () => setWaiting(null), [root]);

  useEffect(() => {
    if (waiting?.what !== "pad") return;
    before.current = meters.raw.buttons ?? 0;
    // Until a moment after, so the chosen button doesn't also do something on the page.
    api.pads(true);
    return () => void setTimeout(() => api.pads(false), 250);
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
      {LANE_PARTS[parts].map((part, i) => (
        <div key={i} className="lane-binding">
          <ButtonCap lane={i} look={looks[i]} size={74} />
          <span className="stage-label" lang={capsLang(part)}>{part}</span>
          <div className="lane-keys">
            <button className={`bind-chip ${is(i, "pad") ? "waiting" : ""}`} onClick={() => setWaiting(is(i, "pad") ? null : { lane: i, what: "pad" })} title={tx("Controller button for {part}", { part })} aria-label={tx("Controller button for {part}: {button}", { part, button: PAD[pad[i]].label })}>
              {is(i, "pad") ? (connected ? tx("Press one") : tx("Connect it")) : PAD[pad[i]].label}
            </button>
            <button className={`bind-chip ${is(i, "key") ? "waiting" : ""}`} onClick={() => setWaiting(is(i, "key") ? null : { lane: i, what: "key" })} title={tx("Key for {part}", { part })} aria-label={tx("Key for {part}: {key}", { part, key: keyName(keys[i]) })}>
              {is(i, "key") ? tx("Press a key") : <kbd>{keyName(keys[i])}</kbd>}
            </button>
          </div>
        </div>
      ))}
      <div className="faint play-buttons-foot">
        <span>{tx("Click a button or key to change it.")}</span>
        {changed && (
          <button className="btn small" onClick={() => save(DEFAULT_PAD, DEFAULT_KEYS)}>{tx("Reset")}</button>
        )}
      </div>
    </div>
  );
}
