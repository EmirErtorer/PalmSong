// Settings, Look: dark or light, the corners, and the app's colours.
import { useState, type CSSProperties } from "react";
import { ColourPicker } from "../components/design/ColourPicker";
import { Row, Segmented, Slider } from "../components/Controls";
import { NowCover } from "../components/Chrome";
import { Logo } from "../components/Logo";
import { IconPlus, IconShuffle, IconTrash } from "../components/Icons";
import { contrast, fromHsv, toHex } from "../lib/colour";
import { chooseTheme, COVER, DEFAULT, deleteTheme, isOwn, LOGO, lookOf, matchAll, newTheme, renameTheme, setColour, useColours, type Mode, type Palette, type Part, type Theme } from "../lib/colours";
import { CORNERS, useCorners } from "../lib/corners";
import { api } from "../lib/api";
import { canFrost, setFrost, useFrost } from "../lib/frost";
import { updateSettings, useStore } from "../lib/store";
import { tx, txc } from "../i18n";
import { isMac } from "../lib/os";

const PAD = tx("The dots that light up on the 3D controller");

const GROUPS: { name: string; parts: { key: Part; name: string; what: string }[] }[] = [
  {
    name: tx("App"),
    parts: [
      { key: "accent", name: tx("Highlight"), what: tx("Buttons and active items") },
      { key: "second", name: tx("Second"), what: tx("Sliders, the song's position and the page you're on") },
      { key: "background", name: tx("Background"), what: tx("Background, cards and lines") },
      { key: "text", name: tx("Text"), what: tx("Words and icons") },
    ],
  },
  {
    name: tx("Music"),
    parts: [
      { key: "voice", name: tx("Voice"), what: tx("The voice on the controller, the Score and the Glow") },
      { key: "inst", name: tx("Instruments"), what: tx("The instruments on the controller, the Score and the Glow") },
      { key: "bass", name: tx("Bass"), what: tx("The bass on the controller, the Score and the Glow") },
      { key: "drums", name: tx("Drums"), what: tx("The drums on the controller, the Score and the Glow") },
    ],
  },
  {
    name: tx("Glow on the controller"),
    parts: [
      { key: "padVoice", name: tx("Voice"), what: PAD },
      { key: "padInst", name: tx("Instruments"), what: PAD },
      { key: "padBass", name: tx("Bass"), what: PAD },
      { key: "padDrums", name: tx("Drums"), what: tx("The ring on each beat, on the 3D controller") },
    ],
  },
  {
    name: tx("Lyrics"),
    parts: [
      { key: "words", name: tx("Words"), what: tx("The words of a song, up to the one being sung") },
      { key: "singer1", name: tx("Singer 2"), what: tx("The second singer's lines. The first singer has the highlight") },
      { key: "singer2", name: tx("Singer 3"), what: tx("The third singer's lines") },
      { key: "singer3", name: tx("Singer 4"), what: tx("The fourth singer's lines") },
    ],
  },
];

export function LookTab() {
  const theme = useStore((s) => s.settings?.theme ?? "dark");
  const [corners, setCorners] = useCorners();
  return (
    <div className="settings-cols">
      <div className="col">
        <div className="card">
          <div className="card-head">
            <h3>{tx("Look")}</h3>
          </div>
          <Row title={tx("Appearance")} sub={isMac ? tx("System follows your Mac's light or dark mode.") : tx("System follows your computer's light or dark mode.")}>
            <Segmented
              id="theme"
              value={theme}
              options={[
                { value: "dark", label: txc("appearance", "Dark") },
                { value: "light", label: txc("appearance", "Light") },
                { value: "system", label: tx("System") },
              ]}
              onChange={(v) => updateSettings((x) => ({ ...x, theme: v }))}
            />
          </Row>
          <Row title={tx("Corners")} sub={tx("Corner roundness.")}>
            <Segmented id="corners" value={corners} options={CORNERS} onChange={setCorners} />
          </Row>
          {canFrost && <WindowLook />}
        </div>
        <Themes />
      </div>
      <div className="col">
        <OwnColours />
      </div>
    </div>
  );
}

/** Solid or frosted, and how much of what's behind the window shows. */
function WindowLook() {
  const { on, see, cards, tint, reduce } = useFrost();
  return (
    <>
      <Row
        title={tx("Window")}
        sub={
          on && reduce ? (
            <>
              {isMac ? tx("Your Mac turns see-through windows off. To use Frosted, turn off “Reduce transparency”.") : tx("Windows has see-through windows turned off. To use Frosted, turn on “Transparency effects”.")}{" "}
              <button className="link" onClick={() => void api.openTransparency()}>
                {isMac ? tx("Open System Settings") : tx("Open Settings")}
              </button>
            </>
          ) : on ? (
            tx("What's behind the window shows through, blurred.")
          ) : (
            tx("Frosted is see-through and blurred.")
          )
        }
      >
        <Segmented
          id="window"
          label={tx("Window")}
          value={on ? "frosted" : "solid"}
          options={[
            { value: "solid", label: tx("Solid") },
            { value: "frosted", label: tx("Frosted") },
          ]}
          onChange={(v) => setFrost({ on: v === "frosted" })}
        />
      </Row>
      {on && !reduce && (
        <div className="sliders frost-sliders">
          <Slider label={tx("Window transparency")} value={see} min={0} max={1} onChange={(v) => setFrost({ see: v })} hint={tx("Higher shows more of what's behind the window")} />
          <Slider label={tx("Card transparency")} value={cards} min={0} max={1} onChange={(v) => setFrost({ cards: v })} hint={tx("Cards are the boxes the settings are in")} />
          <Slider label={tx("Colour tint")} value={tint} min={0} max={1} onChange={(v) => setFrost({ tint: v })} hint={tx("How much of the highlight colour is in the window")} />
        </div>
      )}
    </>
  );
}

/** A small picture of the app in a theme. PalmSong's own has its icon in it. */
function Tile({ theme, mode, on }: { theme: Theme; mode: Mode; on: boolean }) {
  const c = lookOf(theme, mode);
  const own = theme.id === DEFAULT;
  const cover = theme.id === COVER;
  return (
    <button className={`theme ${own ? "default" : ""} ${cover ? "from-cover" : ""} ${on ? "on" : ""}`} aria-pressed={on} onClick={() => chooseTheme(theme.id)} title={own ? tx("{name}: PalmSong's own colours", { name: theme.name }) : cover ? tx("The colours of the cover of what plays") : theme.name}>
      <span className="theme-picture" style={{ "--bg-solid": c.background, "--accent": c.accent, "--second": c.second, "--text": c.text, "--logo-sun": LOGO[mode].sun, "--logo-song": LOGO[mode].song } as CSSProperties}>
        {own ? <Logo /> : cover ? <NowCover /> : <i />}
        <b />
      </span>
      <span dir="auto" className="theme-name ellipsis">{theme.name}</span>
      {own && <span className="theme-default">{tx("Default")}</span>}
    </button>
  );
}

function Themes() {
  const { theme, ready, own, mode } = useColours();
  return (
    <div className="card">
      <div className="card-head">
        <h3>{tx("Colours")}</h3>
      </div>
      <div className="themes">
        {[...ready, ...own].map((t) => (
          <Tile key={t.id} theme={t} mode={mode} on={t.id === theme.id} />
        ))}
        <button className="theme" onClick={() => newTheme(theme)} title={tx("Make your own, starting from {name}", { name: theme.name })}>
          <span className="theme-picture new">
            <IconPlus />
          </span>
          <span className="theme-name">{tx("New")}</span>
        </button>
      </div>
    </div>
  );
}

/** What can't be read well in these colours, if anything. */
function hardToRead(c: Palette): { part: Part; say: string } | null {
  if (contrast(c.text, c.background) < 4.5) return { part: "text", say: tx("The text is hard to read on this background.") };
  if (contrast(c.accent, c.background) < 2.5) return { part: "accent", say: tx("The highlight hardly shows on this background.") };
  return null;
}

/** Any colour for each part of the app. */
function OwnColours() {
  const { theme, mode } = useColours();
  const [part, setPart] = useState<Part>("accent");
  const c = lookOf(theme, mode);
  const own = isOwn(theme);
  const all = GROUPS.flatMap((g) => g.parts);
  const chosen = theme[mode] ?? {};
  const warn = hardToRead(c);
  const surprise = () => matchAll(toHex(fromHsv([Math.random(), 0.45 + Math.random() * 0.4, mode === "dark" ? 1 : 0.65])));
  return (
    <div className="card own-colours">
      <div className="card-head">
        {own ? <input className="search theme-title" aria-label={tx("Name of these colours")} value={theme.name} maxLength={24} onChange={(e) => renameTheme(theme.id, e.target.value)} /> : <h3>{tx("Your own colours")}</h3>}
        {own ? (
          <button className="icon-btn" title={tx("Delete “{name}”", { name: theme.name })} onClick={() => deleteTheme(theme.id)}>
            <IconTrash />
          </button>
        ) : (
          <span className="faint">{tx("Starting from {name}", { name: theme.name })}</span>
        )}
      </div>
      {GROUPS.map((g) => (
        <div key={g.name} className="colour-group">
          <span className="slider-label">{g.name}</span>
          <div className="paint-parts">
            {g.parts.map((p) => (
              <button key={p.key} className={part === p.key ? "on" : ""} aria-pressed={part === p.key} title={p.what} onClick={() => setPart(p.key)}>
                <i style={{ background: c[p.key] }} />
                {p.name}
              </button>
            ))}
          </div>
        </div>
      ))}
      <ColourPicker key={`${part}${theme.id}${mode}`} name={all.find((p) => p.key === part)!.name} value={c[part]} onChange={(hex) => setColour(part, hex)} />
      <div className={`setting-sub own-colours-say ${warn ? "warn" : ""}`} aria-live="polite">
        {warn ? warn.say : `${all.find((p) => p.key === part)!.what}.`}
      </div>
      <div className="row own-colours-acts">
        <button className="btn small" onClick={() => matchAll(c.accent)} title={tx("Set all colours from the highlight")}>{tx("Match everything to the highlight")}</button>
        <button className="btn small" onClick={surprise} title={tx("A look from a random colour")}>
          <IconShuffle />{" "}{tx("Surprise me")}</button>
        {part !== "accent" && own && part in chosen && (
          <button className="btn small" onClick={() => setColour(part, null)} title={tx("Reset to automatic")}>{tx("Automatic")}</button>
        )}
      </div>
    </div>
  );
}
