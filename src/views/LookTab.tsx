// Settings, Look: dark or light, the corners, and the app's colours.
import { useState, type CSSProperties } from "react";
import { ColourPicker } from "../components/design/ColourPicker";
import { Row, Segmented, Slider } from "../components/Controls";
import { NowCover } from "../components/Chrome";
import { Logo } from "../components/Logo";
import { IconPlus, IconShuffle, IconTrash } from "../components/Icons";
import { contrast, fromHsv, toHex } from "../lib/colour";
import { chooseTheme, COVER, DEFAULT, deleteTheme, isOwn, lookOf, matchAll, newTheme, renameTheme, setColour, useColours, type Mode, type Palette, type Part, type Theme } from "../lib/colours";
import { CORNERS, useCorners } from "../lib/corners";
import { api } from "../lib/api";
import { canFrost, setFrost, useFrost } from "../lib/frost";
import { isMac, yourComputer } from "../lib/os";
import { updateSettings, useStore } from "../lib/store";

const GROUPS: { name: string; parts: { key: Part; name: string; what: string }[] }[] = [
  {
    name: "App",
    parts: [
      { key: "accent", name: "Highlight", what: "Buttons and active items" },
      { key: "second", name: "Second", what: "Sliders, the song's position and the page you're on" },
      { key: "background", name: "Background", what: "Background, cards and lines" },
      { key: "text", name: "Text", what: "Words and icons" },
    ],
  },
  {
    name: "Music",
    parts: [
      { key: "voice", name: "Voice", what: "The voice on the controller, the Score and the Glow" },
      { key: "inst", name: "Instruments", what: "The instruments on the controller, the Score and the Glow" },
      { key: "bass", name: "Bass", what: "The bass on the controller, the Score and the Glow" },
      { key: "drums", name: "Drums", what: "The drums on the controller, the Score and the Glow" },
    ],
  },
  {
    name: "Lyrics",
    parts: [
      { key: "words", name: "Words", what: "The words of a song, up to the one being sung" },
      { key: "singer1", name: "Singer 2", what: "The second singer's lines. The first singer has the highlight" },
      { key: "singer2", name: "Singer 3", what: "The third singer's lines" },
      { key: "singer3", name: "Singer 4", what: "The fourth singer's lines" },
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
            <h3>Look</h3>
          </div>
          <Row title="Appearance" sub={`System follows ${yourComputer}'s light or dark mode.`}>
            <Segmented
              id="theme"
              value={theme}
              options={[
                { value: "dark", label: "Dark" },
                { value: "light", label: "Light" },
                { value: "system", label: "System" },
              ]}
              onChange={(v) => updateSettings((x) => ({ ...x, theme: v }))}
            />
          </Row>
          <Row title="Corners" sub="Corner roundness.">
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
        title="Window"
        sub={
          on && reduce ? (
            <>
              {isMac ? "Your Mac turns see-through windows off. To use Frosted, turn off “Reduce transparency”." : "Windows has see-through windows turned off. To use Frosted, turn on “Transparency effects”."}{" "}
              <button className="link" onClick={() => void api.openTransparency()}>
                {isMac ? "Open System Settings" : "Open Settings"}
              </button>
            </>
          ) : on ? (
            "What's behind the window shows through, blurred."
          ) : (
            "Frosted is see-through and blurred."
          )
        }
      >
        <Segmented
          id="window"
          label="Window"
          value={on ? "frosted" : "solid"}
          options={[
            { value: "solid", label: "Solid" },
            { value: "frosted", label: "Frosted" },
          ]}
          onChange={(v) => setFrost({ on: v === "frosted" })}
        />
      </Row>
      {on && !reduce && (
        <div className="sliders frost-sliders">
          <Slider label="Window transparency" value={see} min={0} max={1} onChange={(v) => setFrost({ see: v })} hint="Higher shows more of what's behind the window" />
          <Slider label="Card transparency" value={cards} min={0} max={1} onChange={(v) => setFrost({ cards: v })} hint="Cards are the boxes the settings are in" />
          <Slider label="Colour tint" value={tint} min={0} max={1} onChange={(v) => setFrost({ tint: v })} hint="How much of the highlight colour is in the window" />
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
    <button className={`theme ${own ? "default" : ""} ${cover ? "from-cover" : ""} ${on ? "on" : ""}`} aria-pressed={on} onClick={() => chooseTheme(theme.id)} title={own ? `${theme.name}: PalmSong's own colours` : cover ? "The colours of the cover of what plays" : theme.name}>
      <span className="theme-picture" style={{ "--bg-solid": c.background, "--accent": c.accent, "--blood": c.second, "--text": c.text } as CSSProperties}>
        {own ? <Logo /> : cover ? <NowCover /> : <i />}
        <b />
      </span>
      <span className="theme-name ellipsis">{theme.name}</span>
      {own && <span className="theme-default">Default</span>}
    </button>
  );
}

function Themes() {
  const { theme, ready, own, mode } = useColours();
  return (
    <div className="card">
      <div className="card-head">
        <h3>Colours</h3>
      </div>
      <div className="themes">
        {[...ready, ...own].map((t) => (
          <Tile key={t.id} theme={t} mode={mode} on={t.id === theme.id} />
        ))}
        <button className="theme" onClick={() => newTheme(theme)} title={`Make your own, starting from ${theme.name}`}>
          <span className="theme-picture new">
            <IconPlus />
          </span>
          <span className="theme-name">New</span>
        </button>
      </div>
    </div>
  );
}

/** What can't be read well in these colours, if anything. */
function hardToRead(c: Palette): { part: Part; say: string } | null {
  if (contrast(c.text, c.background) < 4.5) return { part: "text", say: "The text is hard to read on this background." };
  if (contrast(c.accent, c.background) < 2.5) return { part: "accent", say: "The highlight hardly shows on this background." };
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
        {own ? <input className="search theme-title" aria-label="Name of these colours" value={theme.name} maxLength={24} onChange={(e) => renameTheme(theme.id, e.target.value)} /> : <h3>Your own colours</h3>}
        {own ? (
          <button className="icon-btn" title={`Delete “${theme.name}”`} onClick={() => deleteTheme(theme.id)}>
            <IconTrash />
          </button>
        ) : (
          <span className="faint">Starting from {theme.name}</span>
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
        <button className="btn small" onClick={() => matchAll(c.accent)} title="Set all colours from the highlight">
          Match everything to the highlight
        </button>
        <button className="btn small" onClick={surprise} title="A look from a random colour">
          <IconShuffle /> Surprise me
        </button>
        {part !== "accent" && own && part in chosen && (
          <button className="btn small" onClick={() => setColour(part, null)} title="Reset to automatic">
            Automatic
          </button>
        )}
      </div>
    </div>
  );
}
