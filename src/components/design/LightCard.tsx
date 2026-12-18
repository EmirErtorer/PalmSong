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

const SWATCHES: { name: string; color: Rgb }[] = [
  { name: "Violet", color: [120, 60, 255] },
  { name: "Pink", color: [236, 72, 153] },
  { name: "Orange", color: [251, 146, 60] },
  { name: "Green", color: [52, 211, 153] },
  { name: "Blue", color: [56, 189, 248] },
  { name: "White", color: [255, 255, 255] },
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
        <h3>Light</h3>
        <Segmented
          id="light-mode"
          value={l.mode}
          options={[
            { value: "off", label: "Off" },
            { value: "energy", label: "Energy" },
            { value: "static", label: "Colour" },
          ]}
          onChange={(mode) => set({ mode })}
        />
      </div>
      {l.mode === "energy" && <div className="faint light-about">Its colour and brightness follow the music: blue when it's calm, red at the peak.</div>}
      {l.mode === "off" && <div className="faint light-about">The light bar stays dark.</div>}
      {l.mode === "static" && (
        <>
          <div className="swatches">
            <button className={`swatch shell ${is(shell) ? "on" : ""}`} style={{ background: toHex(shell) }} title="Match the shell" aria-label="Match the shell" aria-pressed={is(shell)} onClick={() => set({ color: shell })} />
            {SWATCHES.map((s) => (
              <button key={s.name} className={`swatch ${is(s.color) ? "on" : ""}`} style={{ background: toHex(s.color) }} title={s.name} aria-label={s.name} aria-pressed={is(s.color)} onClick={() => set({ color: s.color })} />
            ))}
            <button className={`swatch any ${!ready || picking ? "on" : ""}`} title="Any colour" aria-label="Any colour" aria-expanded={picking} onClick={() => setPicking(!picking)} />
          </div>
          {picking && <ColourPicker name="Light" value={toHex(l.color)} onChange={(hex) => set({ color: fromHex(hex)! })} />}
        </>
      )}
      {l.mode !== "off" && (
        <div className="setting">
          <div className="setting-text">
            <Slider label="Brightness" value={l.brightness} min={0} max={1} onChange={(brightness) => set({ brightness })} />
          </div>
        </div>
      )}
      <Row title="Flash on beats" sub="Also on hits in the game. Flashing light can cause seizures in some people, so it's off until you turn it on.">
        <Toggle label="Flash on beats" on={l.flash_on_beats} onChange={switchFlash} />
      </Row>
      <Row title="Player lights as level meter" sub="The five small lights under the touchpad show how strong the music is.">
        <Toggle label="Player lights as level meter" on={l.led_meter} onChange={(led_meter) => set({ led_meter })} />
      </Row>
    </div>
  );
}
