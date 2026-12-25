// The controller's colour: the real one's, a ready-made one, or one's own.
import { useEffect, useRef, useState, type CSSProperties } from "react";
import { asLight } from "../../lib/colour";
import { changeLook, lookOn, tryLook, type Paint } from "../../lib/looks";
import { getState, updateSettings, useStore } from "../../lib/store";
import { READY_PAINTS, bodyColourCode, paintById, paintOf } from "../controller/bodyColours";
import { ColourPicker } from "./ColourPicker";
import { lower, tx, txc } from "../../i18n";

const PARTS: { key: keyof Paint; name: string }[] = [
  { key: "shell", name: tx("Shell") },
  { key: "centre", name: tx("Centre") },
  { key: "buttons", name: tx("Buttons") },
  { key: "back", name: txc("side of the controller", "Back") },
];

const dab = (p: Paint) => ({ "--shell": p.shell, "--centre": p.centre }) as CSSProperties;

export function ColourCard() {
  const look = useStore(lookOn);
  const device = useStore((s) => s.device);
  const [part, setPart] = useState<keyof Paint | null>(null);
  const code = device?.colour?.code;
  const { paint } = paintOf(look.colour, code);
  const own = typeof look.colour !== "string";
  const known = bodyColourCode(code);

  // A light that matches the shell goes on matching it, whatever changes the shell.
  const shell = useRef(paint.shell);
  useEffect(() => {
    const was = asLight(shell.current).join();
    shell.current = paint.shell;
    const color = asLight(paint.shell);
    if (was !== color.join() && was === getState().settings?.lights.color.join()) updateSettings((s) => ({ ...s, lights: { ...s.lights, color } }));
  }, [paint.shell]);

  const use = (colour: string) => changeLook((l) => ({ ...l, colour }));
  const set = (key: keyof Paint, hex: string) => {
    // The back goes with the shell until it's given a colour of its own.
    const with_ = key === "shell" && paint.back === paint.shell ? { back: hex } : {};
    tryLook((l) => ({ ...l, colour: { ...paint, ...with_, [key]: hex } }));
  };
  const matched = !device?.connected ? (known ? tx("The last one that was connected.") : tx("Connect it once, and its colour shows here.")) : device.colour ? tx("The colour of the one that's connected.") : known ? tx("Colour unknown. Showing the last one.") : tx("This one doesn't say its colour. Pick one below.");
  const name = look.colour === "match" ? tx("Your controller's own") : own ? tx("Your own") : READY_PAINTS.find((p) => p.id === look.colour)?.name;

  return (
    <div className="card">
      <div className="card-head">
        <h3>{tx("Colour")}</h3>
        <span className="faint">{name}</span>
      </div>
      <button className={`paint-match ${look.colour === "match" ? "on" : ""}`} aria-pressed={look.colour === "match"} onClick={() => look.colour !== "match" && use("match")}>
        <i className="paint-dab" style={dab(paintOf("match", code).paint)} />
        <span>
          <b>{tx("Match my controller")}</b>
          <span className="faint">{matched}</span>
        </span>
      </button>
      <div className="paints">
        {READY_PAINTS.map((p) => (
          <button key={p.id} className={`paint ${look.colour === p.id ? "on" : ""}`} title={p.name} aria-label={p.name} aria-pressed={look.colour === p.id} onClick={() => look.colour !== p.id && use(p.id)}>
            <i className="paint-dab" style={dab(paintById(p.id))} />
          </button>
        ))}
      </div>
      <div className="paint-parts">
        {PARTS.map((p) => (
          <button key={p.key} className={part === p.key ? "on" : ""} aria-expanded={part === p.key} title={tx("Change the {part}'s colour", { part: lower(p.name) })} onClick={() => setPart(part === p.key ? null : p.key)}>
            <i style={{ background: paint[p.key] }} />
            {p.name}
          </button>
        ))}
      </div>
      {part && <ColourPicker key={part + look.id} name={PARTS.find((p) => p.key === part)!.name} value={paint[part]} onChange={(hex) => set(part, hex)} />}
    </div>
  );
}
