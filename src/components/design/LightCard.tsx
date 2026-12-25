// The light bar of the controller, the real one and the one in the picture.
import { useState } from "react";
import { asLight, fromHex, toHex, type Rgb } from "../../lib/colour";
import { lookOn } from "../../lib/looks";
import { updateSettings, useStore } from "../../lib/store";
import type { Settings } from "../../lib/types";
import { Row, Segmented, Slider, Toggle } from "../Controls";
import { paintOf } from "../controller/bodyColours";
import { switchFlash } from "../Overlays";
import { ColourPicker } from "./ColourPicker";
import { tx } from "../../i18n";

const SWATCHES: { name: string; color: Rgb }[] = [
  { name: tx("Violet"), color: [120, 60, 255] },
  { name: tx("Pink"), color: [236, 72, 153] },
  { name: tx("Orange"), color: [251, 146, 60] },
  { name: tx("Green"), color: [52, 211, 153] },
  { name: tx("Blue"), color: [56, 189, 248] },
  { name: tx("White"), color: [255, 255, 255] },
];

const set = (patch: Partial<Settings["lights"]>) => updateSettings((x) => ({ ...x, lights: { ...x.lights, ...patch } }));

export function LightCard() {
  const l = useStore((st) => st.settings!.lights);
  const look = useStore(lookOn);
  const code = useStore((st) => st.device?.colour?.code);
  const [picking, setPicking] = useState(false);
  const shell = asLight(paintOf(look.colour, code).paint.shell);
  const is = (c: Rgb) => c.join() === l.color.join();
  const ready = is(shell) || SWATCHES.some((s) => is(s.color));
  return (
    <div className="card">
      <div className="card-head">
        <h3>{tx("Light")}</h3>
        <Segmented
          id="light-mode"
          value={l.mode}
          options={[
            { value: "off", label: tx("Off") },
            { value: "energy", label: tx("Energy") },
            { value: "static", label: tx("Colour") },
          ]}
          onChange={(mode) => set({ mode })}
        />
      </div>
      {l.mode === "energy" && <div className="faint light-about">{tx("Follows the music: blue when it's calm, red when it peaks.")}</div>}
      {l.mode === "off" && <div className="faint light-about">{tx("The light bar stays dark.")}</div>}
      {l.mode === "static" && (
        <>
          <div className="swatches">
            <button className={`swatch shell ${is(shell) ? "on" : ""}`} style={{ background: toHex(shell) }} title={tx("Match the shell")} aria-label={tx("Match the shell")} aria-pressed={is(shell)} onClick={() => set({ color: shell })} />
            {SWATCHES.map((s) => (
              <button key={s.name} className={`swatch ${is(s.color) ? "on" : ""}`} style={{ background: toHex(s.color) }} title={s.name} aria-label={s.name} aria-pressed={is(s.color)} onClick={() => set({ color: s.color })} />
            ))}
            <button className={`swatch any ${!ready || picking ? "on" : ""}`} title={tx("Any colour")} aria-label={tx("Any colour")} aria-expanded={picking} onClick={() => setPicking(!picking)} />
          </div>
          {picking && <ColourPicker name="Light" value={toHex(l.color)} onChange={(hex) => set({ color: fromHex(hex)! })} />}
        </>
      )}
      {l.mode !== "off" && (
        <div className="setting">
          <div className="setting-text">
            <Slider label={tx("Brightness")} value={l.brightness} min={0} max={1} onChange={(brightness) => set({ brightness })} />
          </div>
        </div>
      )}
      <Row title={tx("Flash on beats")} sub={tx("Also on hits in the game. Flashing light can cause seizures in some people, so it's off until you turn it on.")}>
        <Toggle label={tx("Flash on beats")} on={l.flash_on_beats} onChange={switchFlash} />
      </Row>
      <Row title={tx("Player lights as level meter")} sub={tx("The five small lights under the touchpad show how strong the music is.")}>
        <Toggle label={tx("Player lights as level meter")} on={l.led_meter} onChange={(led_meter) => set({ led_meter })} />
      </Row>
    </div>
  );
}
