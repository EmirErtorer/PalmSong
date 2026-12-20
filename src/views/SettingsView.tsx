import { setState, updateSettings, useStore } from "../lib/store";
import { api } from "../lib/api";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useState } from "react";
import type { CoverInfo } from "../lib/types";
import { Row, Segmented, Slider, Toggle } from "../components/Controls";
import { TriggerPicker } from "../components/Picks";
import { IconDownload } from "../components/Icons";
import { checkForUpdates } from "../lib/updates";
import { ButtonGuide, TouchGuide } from "../components/Welcome";
import { CheckTab } from "./CheckTab";
import { DataTab } from "./DataTab";
import { SyncTab } from "./SyncTab";
import { size } from "../lib/size";
import { isMac, trayIcon, yourComputer } from "../lib/os";
import { DEFAULT_CORNERS, useCorners } from "../lib/corners";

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
            { value: "data", label: "Storage and backup" },
          ]}
          onChange={(settingsTab) => setState({ settingsTab })}
        />
      </div>
      {tab === "general" && <General />}
      {tab === "sync" && <SyncTab />}
      {tab === "check" && <CheckTab />}
      {tab === "data" && <DataTab />}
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
            <h3>Adaptive triggers</h3>
          </div>
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">Effect</div>
              <div className="setting-sub">Pulse: a short push on each downbeat. Build: resistance rises before drops and releases on the drop.</div>
            </div>
            <TriggerPicker id="trig-mode" value={s.triggers.mode} />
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
            <h3>Controller</h3>
          </div>
          <Row title="Colours, stickers and light" sub="How your controller looks, and what its light bar does, are set on the Controller page.">
            <button className="btn" onClick={() => setState({ view: "controller" })}>
              Open Controller
            </button>
          </Row>
        </div>

        <div className="card">
          <div className="card-head">
            <h3>Lyrics</h3>
          </div>
          <Row title="Lyrics settings" sub="Models, timing and translation are set on the Lyrics page, beside the words.">
            <button className="btn" onClick={() => setState({ view: "lyrics" })}>
              Open Lyrics
            </button>
          </Row>
        </div>
        <UpdateSettings />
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
            <Row title="Use the touchpad" sub="One finger moves around, two fingers control the music.">
              <Toggle label="Use the touchpad" on={s.touchpad} onChange={(v) => updateSettings((x) => ({ ...x, touchpad: v }))} />
            </Row>
          )}
          {s.controllerRemote && s.touchpad && (
            <Row
              title="Scroll like a phone"
              sub={s.touchpadLikePhone ? "The page moves with your finger: slide up to go further down." : "The highlight moves with your finger: slide down to go further down."}
            >
              <Toggle label="Scroll like a phone" on={s.touchpadLikePhone} onChange={(v) => updateSettings((x) => ({ ...x, touchpadLikePhone: v }))} />
            </Row>
          )}
          {s.controllerRemote && (
            <div className="setting">
              <ButtonGuide />
            </div>
          )}
          {s.controllerRemote && s.touchpad && (
            <div className="setting">
              <TouchGuide />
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
          <CornersSetting />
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
              <div className="setting-title">{trayIcon} pulses with the beat</div>
            </div>
            <Toggle label={`${trayIcon} pulses with the beat`} on={s.trayPulse} onChange={(v) => updateSettings((x) => ({ ...x, trayPulse: v }))} />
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

/** Music playback and cover art. */
/** How round every corner is, and whether pills stay round. */
function CornersSetting() {
  const [c, setC] = useCorners();
  return (
    <>
      <div className="setting">
        <div className="setting-text">
          <Slider label="Corners" value={c.size} min={0} max={24} step={1} format={(v) => `${v} px`} onChange={(size) => setC({ ...c, size })} />
        </div>
        <button className="btn" disabled={c.size === DEFAULT_CORNERS.size && c.pills} onClick={() => setC(DEFAULT_CORNERS)}>
          Reset
        </button>
      </div>
      <Row title="Round pills" sub="Pill-shaped buttons stay fully round. Off, they follow Corners like the rest.">
        <Toggle label="Round pills" on={c.pills} onChange={(pills) => setC({ ...c, pills })} />
      </Row>
    </>
  );
}

function LibrarySettings() {
  const s = useStore((st) => st.settings)!;
  const level = useStore((st) => st.player?.level ?? 1);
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
    </div>
  );
}

/** The version, and whether there's a newer one. */
function UpdateSettings() {
  const on = useStore((st) => st.settings?.lookForUpdates !== false);
  const early = useStore((st) => !!st.settings?.earlyVersions);
  const u = useStore((st) => st.update);
  const [busy, setBusy] = useState(false);
  const check = async () => {
    setBusy(true);
    await checkForUpdates();
    setBusy(false);
  };
  const checked = u?.checkedAt ? `Last checked ${new Date(u.checkedAt * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" })}.` : "Not checked yet.";
  return (
    <div className="card">
      <div className="card-head">
        <h3>Updates</h3>
      </div>
      <Row title={u?.newer ? `PalmSong ${u.newer.version} is out` : `PalmSong ${u?.version ?? ""}`} sub={u?.newer ? `You have ${u.version}.${u.newer.early ? " It's an early version." : ""}` : checked}>
        {u?.newer ? (
          <button className="btn primary" onClick={() => setState({ updateOpen: true })}>
            <IconDownload /> See what's in it
          </button>
        ) : (
          <button className="btn" disabled={busy} onClick={check}>
            {busy ? "Checking…" : "Check now"}
          </button>
        )}
      </Row>
      <Row title="Look for updates" sub="Asks GitHub once a day. Nothing about you or your music is sent, and nothing installs by itself.">
        <Toggle label="Look for updates" on={on} onChange={(v) => updateSettings((x) => ({ ...x, lookForUpdates: v }))} />
      </Row>
      <Row title="Early versions" sub="Try what's next before it's finished. Switched off, you stay on yours until a finished one passes it.">
        <Toggle label="Early versions" on={early} onChange={(v) => updateSettings((x) => ({ ...x, earlyVersions: v }))} />
      </Row>
    </div>
  );
}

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
          {info && !busy && info.files > 0 && ` Covers use ${size(info.bytes)} now.`}
          {info && !busy && !on && info.keptSmall > 0 &&
            ` ${info.keptSmall} ${info.keptSmall === 1 ? "cover stays" : "covers stay"} small: ${info.keptSmall === 1 ? "its song" : "their songs"} couldn't be read (moved, or on a drive that isn't connected).`}
        </div>
      </div>
      <Toggle label="Smaller cover art" on={on} onChange={(v) => updateSettings((x) => ({ ...x, shrinkCovers: v }))} />
    </div>
  );
}
