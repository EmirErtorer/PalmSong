import { updateSettings, useStore } from "../lib/store";
import { Segmented, Slider, Toggle } from "../components/Controls";

const SWATCHES: [number, number, number][] = [
  [120, 60, 255],
  [236, 72, 153],
  [251, 146, 60],
  [52, 211, 153],
  [56, 189, 248],
  [255, 255, 255],
];

export function SettingsView() {
  const s = useStore((st) => st.settings);
  if (!s) return null;
  return (
    <div className="col" style={{ gap: 16, maxWidth: 820 }}>
      <div>
        <h1>Settings</h1>
        <div className="muted" style={{ marginTop: 4 }}>
          Lightbar, adaptive triggers and app behaviour. Feel settings live on the Feel page.
        </div>
      </div>

      <div className="card">
        <div className="card-head">
          <h3>Lightbar</h3>
        </div>
        <div className="setting">
          <div className="setting-text">
            <div className="setting-title">Mode</div>
            <div className="setting-sub">Energy: colour and brightness follow the music.</div>
          </div>
          <Segmented
            id="light-mode"
            value={s.lights.mode}
            options={[
              { value: "off", label: "Off" },
              { value: "energy", label: "Energy" },
              { value: "static", label: "Fixed colour" },
            ]}
            onChange={(mode) => updateSettings((x) => ({ ...x, lights: { ...x.lights, mode } }))}
          />
        </div>
        {s.lights.mode === "static" && (
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">Colour</div>
            </div>
            <div className="swatches">
              {SWATCHES.map((c) => (
                <button
                  key={c.join()}
                  className={`swatch ${c.join() === s.lights.color.join() ? "on" : ""}`}
                  style={{ background: `rgb(${c.join(",")})` }}
                  onClick={() => updateSettings((x) => ({ ...x, lights: { ...x.lights, color: c } }))}
                />
              ))}
            </div>
          </div>
        )}
        <div className="setting">
          <div className="setting-text">
            <Slider
              label="Brightness"
              value={s.lights.brightness}
              min={0}
              max={1}
              onChange={(v) => updateSettings((x) => ({ ...x, lights: { ...x.lights, brightness: v } }))}
            />
          </div>
        </div>
        <div className="setting">
          <div className="setting-text">
            <div className="setting-title">Flash on beats</div>
            <div className="setting-sub">A quick flash on every beat, brighter on the downbeat.</div>
          </div>
          <Toggle on={s.lights.flash_on_beats} onChange={(v) => updateSettings((x) => ({ ...x, lights: { ...x.lights, flash_on_beats: v } }))} />
        </div>
        <div className="setting">
          <div className="setting-text">
            <div className="setting-title">Player LEDs as level meter</div>
          </div>
          <Toggle on={s.lights.led_meter} onChange={(v) => updateSettings((x) => ({ ...x, lights: { ...x.lights, led_meter: v } }))} />
        </div>
      </div>

      <div className="card">
        <div className="card-head">
          <h3>Adaptive triggers</h3>
        </div>
        <div className="setting">
          <div className="setting-text">
            <div className="setting-title">Effect</div>
            <div className="setting-sub">Pulse: a short push on each downbeat. Build: resistance rises before drops and releases on the drop.</div>
          </div>
          <Segmented
            id="trig-mode"
            value={s.triggers.mode}
            options={[
              { value: "off", label: "Off" },
              { value: "downbeats", label: "Pulse" },
              { value: "tension", label: "Build" },
              { value: "both", label: "Both" },
            ]}
            onChange={(mode) => updateSettings((x) => ({ ...x, triggers: { ...x.triggers, mode } }))}
          />
        </div>
        <div className="setting">
          <div className="setting-text">
            <Slider
              label="Strength"
              value={s.triggers.strength}
              min={0}
              max={1}
              onChange={(v) => updateSettings((x) => ({ ...x, triggers: { ...x.triggers, strength: v } }))}
            />
          </div>
        </div>
      </div>

      <div className="card">
        <div className="card-head">
          <h3>App</h3>
        </div>
        <div className="setting">
          <div className="setting-text">
            <div className="setting-title">Appearance</div>
            <div className="setting-sub">System follows your Mac's light or dark mode.</div>
          </div>
          <Segmented
            id="theme"
            value={s.theme ?? "system"}
            options={[
              { value: "system", label: "System" },
              { value: "light", label: "Light" },
              { value: "dark", label: "Dark" },
            ]}
            onChange={(theme) => updateSettings((x) => ({ ...x, theme }))}
          />
        </div>
        <div className="setting">
          <div className="setting-text">
            <div className="setting-title">Hide Dock icon</div>
            <div className="setting-sub">Run from the menu bar only. Closing the window always keeps the app in the menu bar.</div>
          </div>
          <Toggle on={s.hideDock} onChange={(v) => updateSettings((x) => ({ ...x, hideDock: v }))} />
        </div>
        <div className="setting">
          <div className="setting-text">
            <div className="setting-title">Menu-bar icon pulses with the beat</div>
          </div>
          <Toggle on={s.trayPulse} onChange={(v) => updateSettings((x) => ({ ...x, trayPulse: v }))} />
        </div>
      </div>
    </div>
  );
}
