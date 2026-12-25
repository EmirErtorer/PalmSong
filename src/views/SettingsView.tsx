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
import { CheckTab, DetailsTab } from "./CheckTab";
import { DataTab } from "./DataTab";
import { SyncTab } from "./SyncTab";
import { size } from "../lib/size";
import { isMac, trayIcon } from "../lib/os";
import { LookTab } from "./LookTab";
import { TextTab } from "./TextTab";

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
            { value: "look", label: "Look" },
            { value: "text", label: "Text" },
            { value: "controller", label: "Controller" },
            { value: "sync", label: "Sync" },
            { value: "check", label: "Check" },
            { value: "details", label: "Details" },
            { value: "data", label: "Storage and backup" },
          ]}
          onChange={(settingsTab) => setState({ settingsTab })}
        />
      </div>
      {tab === "general" && <General />}
      {tab === "look" && <LookTab />}
      {tab === "text" && <TextTab />}
      {tab === "controller" && <ControllerSettings />}
      {tab === "sync" && <SyncTab />}
      {tab === "check" && <CheckTab />}
      {tab === "details" && <DetailsTab />}
      {tab === "data" && <DataTab />}
    </div>
  );
}

function General() {
  const s = useStore((st) => st.settings)!;
  return (
    <div className="settings-cols">
      <div className="col">
        <div className="card">
          <div className="card-head">
            <h3>App</h3>
          </div>
          <LoudnessSetting />
          {isMac && (
            <Row title="Hide Dock icon" sub="Run from the menu bar only.">
              <Toggle label="Hide Dock icon" on={s.hideDock} onChange={(v) => updateSettings((x) => ({ ...x, hideDock: v }))} />
            </Row>
          )}
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">{trayIcon} pulses with the beat</div>
            </div>
            <Toggle label={`${trayIcon} pulses with the beat`} on={s.trayPulse} onChange={(v) => updateSettings((x) => ({ ...x, trayPulse: v }))} />
          </div>
          <Row title="Welcome" sub="Replay the introduction.">
            <button className="btn" onClick={() => updateSettings((x) => ({ ...x, welcomed: false }))}>
              Show it again
            </button>
          </Row>
        </div>
      </div>
      <div className="col">
        <div className="card">
          <div className="card-head">
            <h3>Library</h3>
          </div>
          <CoverSetting />
        </div>
        <UpdateSettings />
      </div>
    </div>
  );
}

/** The triggers, and the controller as a remote with its guides beside it. */
function ControllerSettings() {
  const s = useStore((st) => st.settings)!;
  return (
    <div className="settings-cols">
      <div className="col">
        <div className="card">
          <div className="card-head">
            <h3>Adaptive triggers</h3>
          </div>
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">Effect</div>
              <div className="setting-sub">Pulse: kicks on each bar. Build: tightens before a drop.</div>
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
            <h3>Controller as a remote</h3>
          </div>
          <Row title="Use the controller as a remote" sub="Only while PalmSong is in front, so your games aren't affected.">
            <Toggle label="Use the controller as a remote" on={s.controllerRemote} onChange={(v) => updateSettings((x) => ({ ...x, controllerRemote: v }))} />
          </Row>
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
        </div>
      </div>
      <div className="col">
        <div className="card">
          <div className="card-head">
            <h3>Buttons and touchpad</h3>
          </div>
          <div className="setting">
            <ButtonGuide />
          </div>
          <div className="setting">
            <TouchGuide />
          </div>
        </div>
      </div>
    </div>
  );
}

/** Turning loud songs down to match quieter ones. */
function LoudnessSetting() {
  const s = useStore((st) => st.settings)!;
  const level = useStore((st) => st.player?.level ?? 1);
  const db = level < 0.999 ? `${(20 * Math.log10(level)).toFixed(1)} dB` : null;
  return (
    <div className="setting">
      <div className="setting-text">
        <div className="setting-title">Even out loudness</div>
        <div className="setting-sub">
          Turns loud songs down to match quieter ones. Never turns anything up.
          {s.levelVolume !== false && db && ` This song: ${db}.`}
        </div>
      </div>
      <Toggle label="Even out loudness" on={s.levelVolume !== false} onChange={(v) => updateSettings((x) => ({ ...x, levelVolume: v }))} />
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
      <Row title="Look for updates" sub="Checks GitHub once a day. You choose when to install.">
        <Toggle label="Look for updates" on={on} onChange={(v) => updateSettings((x) => ({ ...x, lookForUpdates: v }))} />
      </Row>
      <Row title="Early versions" sub="Get test versions before they're finished.">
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
              ? "Covers are shrunk to save space. Turn off to restore them."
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
