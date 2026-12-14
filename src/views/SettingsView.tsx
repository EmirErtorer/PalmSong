import { setState, toast, updateSettings, useStore } from "../lib/store";
import { api } from "../lib/api";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import type { CoverInfo } from "../lib/types";
import { IconFolder, IconX } from "../components/Icons";
import { pickFiles } from "./FeelView";
import { Segmented, Slider, Toggle } from "../components/Controls";
import { switchFlash } from "../components/Overlays";
import { ButtonGuide } from "../components/Welcome";
import { CheckTab } from "./CheckTab";
import { SyncTab } from "./SyncTab";
import { isMac, yourComputer } from "../lib/os";

const SWATCHES: [number, number, number][] = [
  [120, 60, 255],
  [236, 72, 153],
  [251, 146, 60],
  [52, 211, 153],
  [56, 189, 248],
  [255, 255, 255],
];

export function SettingsView() {
  const ready = useStore((st) => !!st.settings);
  const tab = useStore((st) => st.settingsTab);
  if (!ready) return null;
  return (
    <div className="col" style={{ gap: 16 }}>
      <div className="row" style={{ justifyContent: "space-between", alignItems: "flex-end", flexWrap: "wrap" }}>
        <h1>Settings</h1>
        <Segmented
          id="settings-tab"
          value={tab}
          options={[
            { value: "general", label: "General" },
            { value: "sync", label: "Sync" },
            { value: "check", label: "Controller check" },
          ]}
          onChange={(settingsTab) => setState({ settingsTab })}
        />
      </div>
      {tab === "general" && <General />}
      {tab === "sync" && <SyncTab />}
      {tab === "check" && <CheckTab />}
    </div>
  );
}

function General() {
  const s = useStore((st) => st.settings)!;
  return (
    <div className="settings-cols general">
      <div className="col">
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
              <div className="setting-sub">Also on hits in the game. Flashing light can cause seizures in some people, so it's off until you turn it on.</div>
            </div>
            <Toggle label="Flash on beats" on={s.lights.flash_on_beats} onChange={switchFlash} />
          </div>
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">Player lights as level meter</div>
            </div>
            <Toggle label="Player lights as level meter" on={s.lights.led_meter} onChange={(v) => updateSettings((x) => ({ ...x, lights: { ...x.lights, led_meter: v } }))} />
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
            <h3>Lyrics</h3>
          </div>
          <div className="setting">
            <div>
              <div className="setting-title">Lyrics have their own page now</div>
              <div className="setting-sub">Writing lyrics, timing them, translating them and the models for it are all on the Lyrics page, under Settings.</div>
            </div>
            <button className="btn small" onClick={() => setState({ view: "lyrics" })}>
              Open Lyrics
            </button>
          </div>
        </div>
      </div>
      <div className="col">
        <div className="card">
          <div className="card-head">
            <h3>Controller buttons</h3>
          </div>
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">Use the controller as a remote</div>
              <div className="setting-sub">Only while PalmSong is in front, so your games aren't affected.</div>
            </div>
            <Toggle label="Use the controller as a remote" on={s.controllerRemote} onChange={(v) => updateSettings((x) => ({ ...x, controllerRemote: v }))} />
          </div>
          {s.controllerRemote && (
            <div className="setting">
              <ButtonGuide />
            </div>
          )}
        </div>

        <div className="card">
          <div className="card-head">
            <h3>App</h3>
          </div>
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">Appearance</div>
              <div className="setting-sub">System follows {yourComputer}'s light or dark mode.</div>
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
          {isMac && (
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">Hide Dock icon</div>
              <div className="setting-sub">Run from the menu bar only. Closing the window always keeps the app in the menu bar.</div>
            </div>
            <Toggle label="Hide Dock icon" on={s.hideDock} onChange={(v) => updateSettings((x) => ({ ...x, hideDock: v }))} />
          </div>
          )}
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">Menu-bar icon pulses with the beat</div>
            </div>
            <Toggle label="Menu-bar icon pulses with the beat" on={s.trayPulse} onChange={(v) => updateSettings((x) => ({ ...x, trayPulse: v }))} />
          </div>
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">Welcome</div>
              <div className="setting-sub">The first steps again, with the instruments to feel.</div>
            </div>
            <button className="btn" onClick={() => updateSettings((x) => ({ ...x, welcomed: false }))}>
              Show it again
            </button>
          </div>
        </div>
        <LibrarySettings />
      </div>
    </div>
  );
}

/** Music playback and the library's folders. */
function LibrarySettings() {
  const s = useStore((st) => st.settings)!;
  const level = useStore((st) => st.player?.level ?? 1);
  const folders = s.folders ?? [];
  const db = level < 0.999 ? `${(20 * Math.log10(level)).toFixed(1)} dB` : null;
  return (
    <div className="card">
      <div className="card-head">
        <h3>Music and library</h3>
      </div>
      <div className="setting">
        <div className="setting-text">
          <div className="setting-title">Even out loudness</div>
          <div className="setting-sub">
            Loud songs are turned down to match quieter ones, so the volume doesn't jump between songs. Never turns anything up.
            {s.levelVolume !== false && db && ` This song: ${db}.`}
          </div>
        </div>
        <Toggle label="Even out loudness" on={s.levelVolume !== false} onChange={(v) => updateSettings((x) => ({ ...x, levelVolume: v }))} />
      </div>
      <CoverSetting />
      <div className="setting" style={{ alignItems: "flex-start" }}>
        <div className="setting-text" style={{ minWidth: 0, flex: 1 }}>
          <div className="setting-title">Watched folders</div>
          <div className="setting-sub">
            {folders.length
              ? "New songs put in these folders join the library by themselves (checked at start and every ten minutes). Moved songs stay in their playlists."
              : "Folders you add to the library are watched for new songs."}
          </div>
          {folders.map((f) => (
            <div key={f} className="folder-row">
              <IconFolder />
              <span className="ellipsis" title={f}>
                {f}
              </span>
              <button
                className="icon-btn"
                title="Stop watching this folder (its songs stay in the library)"
                onClick={() => updateSettings((x) => ({ ...x, folders: (x.folders ?? []).filter((y) => y !== f) }))}
              >
                <IconX />
              </button>
            </div>
          ))}
        </div>
        <div className="row" style={{ gap: 6 }}>
          <button className="btn small" onClick={() => pickFiles(true)}>
            Add folder
          </button>
          {folders.length > 0 && (
            <button
              className="btn small"
              onClick={() => {
                api.libraryRescan();
                toast("Looking for new songs…");
              }}
            >
              Check now
            </button>
          )}
        </div>
      </div>
    </div>
  );
}

// A space that never breaks keeps "174 MB" on one line.
const mb = (bytes: number) => (bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)}\u00a0GB` : `${Math.max(1, Math.round(bytes / 1e6))}\u00a0MB`);

/** Smaller cover art: the space covers use, and the shrink or restore going on. */
function CoverSetting() {
  const on = useStore((st) => !!st.settings?.shrinkCovers);
  const [info, setInfo] = useState<CoverInfo | null>(null);
  useEffect(() => {
    api.coversInfo().then(setInfo);
    const un = listen<CoverInfo>("covers", (e) => setInfo(e.payload));
    return () => {
      un.then((f) => f());
    };
  }, []);
  const busy = info?.busy && info.total > 0;
  return (
    <div className="setting">
      <div className="setting-text">
        <div className="setting-title">Smaller cover art</div>
        <div className="setting-sub">
          {busy
            ? `${on ? "Shrinking" : "Bringing back full-size"} covers… ${info!.done} of ${info!.total}`
            : on
              ? "Covers are kept at 600 px, enough for anything PalmSong shows. Turn it off to bring back the full-size art from your songs."
              : "Keeps cover art at 600 px to save space. Your song files are never changed."}
          {info && !busy && info.files > 0 && ` Covers use ${mb(info.bytes)} now.`}
          {info && !busy && !on && info.keptSmall > 0 &&
            ` ${info.keptSmall} ${info.keptSmall === 1 ? "cover stays" : "covers stay"} small: ${info.keptSmall === 1 ? "its song" : "their songs"} couldn't be read (moved, or on a drive that isn't connected).`}
        </div>
      </div>
      <Toggle label="Smaller cover art" on={on} onChange={(v) => updateSettings((x) => ({ ...x, shrinkCovers: v }))} />
    </div>
  );
}
