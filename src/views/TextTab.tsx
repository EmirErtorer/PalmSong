// Settings, Text: how big, in which fonts and in which colours.
import { useMemo, useState, type FormEvent } from "react";
import { Row, Segmented } from "../components/Controls";
import { ColourPicker } from "../components/design/ColourPicker";
import { lookOf, setColour, useColours } from "../lib/colours";
import { css, FONTS, hasFont, PLACES, setFont, setLyricsSize, setSize, SIZES, useText, type Place } from "../lib/text";
import { tx } from "../i18n";

const LYRICS = [
  { value: 0.8, label: tx("Small") },
  { value: 1, label: tx("Normal") },
  { value: 1.25, label: tx("Large") },
  { value: 1.5, label: tx("Huge") },
];

const texts = (sizes: { value: number; label: string }[]) => sizes.map((s) => ({ ...s, value: String(s.value) }));

export function TextTab() {
  const { size, lyrics } = useText();
  return (
    <div className="settings-cols">
      <div className="col">
        <div className="card">
          <div className="card-head">
            <h3>{tx("Size")}</h3>
          </div>
          <Row title={tx("App")} sub={tx("Everything but the menu-bar panel.")}>
            <Segmented id="text-size" value={String(size)} options={texts(SIZES)} onChange={(v) => setSize(+v)} />
          </Row>
          <Row title={tx("Lyrics")} sub={tx("Long lines wrap.")}>
            <Segmented id="lyrics-size" value={String(lyrics)} options={texts(LYRICS)} onChange={(v) => setLyricsSize(+v)} />
          </Row>
        </div>
        <TextColours />
      </div>
      <div className="col">
        <Fonts />
      </div>
    </div>
  );
}

/** The two colours of the theme that are about text. */
function TextColours() {
  const { theme, mode } = useColours();
  const [part, setPart] = useState<"text" | "words">("text");
  const c = lookOf(theme, mode);
  return (
    <div className="card own-colours">
      <div className="card-head">
        <h3>{tx("Colour")}</h3>
        {theme[mode]?.[part] && theme.id.startsWith("own-") && (
          <button className="btn small" onClick={() => setColour(part, null)} title={tx("Reset to automatic")}>{tx("Automatic")}</button>
        )}
      </div>
      <div className="paint-parts text-parts">
        {(["text", "words"] as const).map((p) => (
          <button key={p} className={part === p ? "on" : ""} aria-pressed={part === p} onClick={() => setPart(p)}>
            <i style={{ background: c[p] }} />
            {p === "text" ? tx("App") : tx("Lyrics")}
          </button>
        ))}
      </div>
      <ColourPicker key={`${part}${theme.id}${mode}`} name={part === "text" ? tx("Text") : tx("Lyrics")} value={c[part]} onChange={(hex) => setColour(part, hex)} />
    </div>
  );
}

function Fonts() {
  const { fonts } = useText();
  const [place, setPlace] = useState<Place>("app");
  const [typed, setTyped] = useState("");
  const [missing, setMissing] = useState("");
  const here = useMemo(() => FONTS.filter((f) => hasFont(f.name)), []);
  const now = fonts[place];
  const known = !now || here.some((f) => css(f.name) === now);
  const add = (e: FormEvent) => {
    e.preventDefault();
    const name = typed.trim();
    if (!name) return;
    if (!hasFont(name)) return setMissing(name);
    setMissing("");
    setTyped("");
    setFont(place, css(name));
  };
  return (
    <div className="card fonts">
      <div className="card-head">
        <h3>{tx("Fonts")}</h3>
        <Segmented id="font-place" value={place} options={PLACES.map(({ value, label }) => ({ value, label }))} onChange={setPlace} />
      </div>
      <div className="setting-sub">{PLACES.find((p) => p.value === place)!.what}.</div>
      <div className="font-list">
        <button className={now ? "" : "on"} aria-pressed={!now} onClick={() => setFont(place, null)}>{tx("PalmSong's")}</button>
        {here.map((f) => (
          <button key={f.name} className={`ellipsis ${now === css(f.name) ? "on" : ""}`} aria-pressed={now === css(f.name)} style={{ fontFamily: css(f.name) }} onClick={() => setFont(place, css(f.name))}>
            {f.label ?? f.name}
          </button>
        ))}
        {!known && (
          <button className="ellipsis on" aria-pressed style={{ fontFamily: now }}>
            {now!.replace(/"/g, "")}
          </button>
        )}
      </div>
      <form className="row font-any" onSubmit={add}>
        <input className="search" placeholder={tx("Any other font on this computer")} aria-label={tx("Name of a font")} value={typed} onChange={(e) => setTyped(e.target.value)} />
        <button className="btn small" disabled={!typed.trim()}>{tx("Use it")}</button>
      </form>
      <div className="setting-sub" aria-live="polite">
        {missing && tx("“{font}” isn't on this computer.", { font: missing })}
      </div>
      <div className="font-sample">
        <h2>{tx("Your music, in your hands")}</h2>
        <p>{tx("Every beat, bass line and word.")}</p>
        <p className="font-sample-lyrics">{tx("The words light up as they're sung")}</p>
        <span>03 — 2:45</span>
      </div>
    </div>
  );
}
