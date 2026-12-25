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
import { LookTab } from "./LookTab";
import { TextTab } from "./TextTab";
import { Licences } from "../components/Licences";
import { lang, langTag, num, pickLanguage, pickedLanguage, systemLanguage, tx, txn } from "../i18n";
import { LANGUAGES, type LangCode } from "../i18n/languages";
import { isMac, trayPulses } from "../lib/os";

export function SettingsView() {
  const ready = useStore((st) => !!st.settings);
  const tab = useStore((st) => st.settingsTab);
  if (!ready) return null;
  return (
    <div className="col" style={{ gap: 16 }}>
      <div className="row" style={{ justifyContent: "space-between", alignItems: "flex-end", flexWrap: "wrap" }}>
        <h1>{tx("Settings")}</h1>
        <Segmented
          id="settings-tab"
          value={tab}
          options={[
            { value: "general", label: tx("General") },
            { value: "look", label: tx("Look") },
            { value: "text", label: tx("Text") },
            { value: "controller", label: tx("Controller") },
            { value: "sync", label: tx("Sync") },
            { value: "check", label: tx("Check") },
            { value: "details", label: tx("Details") },
            { value: "data", label: tx("Storage and backup") },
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
            <h3>{tx("App")}</h3>
          </div>
          <LanguageSetting />
          <LoudnessSetting />
          {isMac && (
            <Row title={tx("Hide Dock icon")} sub={tx("Run from the menu bar only.")}>
              <Toggle label={tx("Hide Dock icon")} on={s.hideDock} onChange={(v) => updateSettings((x) => ({ ...x, hideDock: v }))} />
            </Row>
          )}
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">{trayPulses}</div>
            </div>
            <Toggle label={trayPulses} on={s.trayPulse} onChange={(v) => updateSettings((x) => ({ ...x, trayPulse: v }))} />
          </div>
          <Row title={tx("Welcome")} sub={tx("Replay the introduction.")}>
            <button className="btn" onClick={() => updateSettings((x) => ({ ...x, welcomed: false }))}>{tx("Show it again")}</button>
          </Row>
          <Licences />
        </div>
      </div>
      <div className="col">
        <div className="card">
          <div className="card-head">
            <h3>{tx("Library")}</h3>
          </div>
          <CoverSetting />
        </div>
        <UpdateSettings />
      </div>
    </div>
  );
}

/** The app's language: the system's, or one picked here. */
function LanguageSetting() {
  const name = (code: string) => LANGUAGES.find((l) => l.code === code)?.name;
  return (
    // Also in English, for finding the way back out of a language one can't read.
    <Row title={tx("Language")} sub={lang === "en" ? "" : "Language"}>
      <select aria-label={tx("Language")} value={pickedLanguage() ?? ""} onChange={(e) => pickLanguage((e.target.value || null) as LangCode | null, { view: "settings", settingsTab: "general" })}>
        <option value="">{tx("Same as the system ({language})", { language: name(systemLanguage()) })}</option>
        {LANGUAGES.map((l) => (
          <option key={l.code} value={l.code}>
            {l.name}
          </option>
        ))}
      </select>
    </Row>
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
            <h3>{tx("Adaptive triggers")}</h3>
          </div>
          <div className="setting">
            <div className="setting-text">
              <div className="setting-title">{tx("Effect")}</div>
              <div className="setting-sub">{tx("Pulse: kicks on each bar. Build: tightens before a drop.")}</div>
            </div>
            <TriggerPicker id="trig-mode" value={s.triggers.mode} />
          </div>
          <div className="setting">
            <div className="setting-text">
              <Slider
                label={tx("Strength")}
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
            <h3>{tx("Controller as a remote")}</h3>
          </div>
          <Row title={tx("Use the controller as a remote")} sub={tx("Only while PalmSong is in front, so your games aren't affected.")}>
            <Toggle label={tx("Use the controller as a remote")} on={s.controllerRemote} onChange={(v) => updateSettings((x) => ({ ...x, controllerRemote: v }))} />
          </Row>
          {s.controllerRemote && (
            <Row title={tx("Use the touchpad")} sub={tx("One finger moves around, two fingers control the music.")}>
              <Toggle label={tx("Use the touchpad")} on={s.touchpad} onChange={(v) => updateSettings((x) => ({ ...x, touchpad: v }))} />
            </Row>
          )}
          {s.controllerRemote && s.touchpad && (
            <Row
              title={tx("Scroll like a phone")}
              sub={s.touchpadLikePhone ? tx("The page moves with your finger: slide up to go further down.") : tx("The highlight moves with your finger: slide down to go further down.")}
            >
              <Toggle label={tx("Scroll like a phone")} on={s.touchpadLikePhone} onChange={(v) => updateSettings((x) => ({ ...x, touchpadLikePhone: v }))} />
            </Row>
          )}
        </div>
      </div>
      <div className="col">
        <div className="card">
          <div className="card-head">
            <h3>{tx("Buttons and touchpad")}</h3>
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
  const db = level < 0.999 ? `${num(20 * Math.log10(level), 1)} dB` : null;
  return (
    <div className="setting">
      <div className="setting-text">
        <div className="setting-title">{tx("Even out loudness")}</div>
        <div className="setting-sub">{tx("Turns loud songs down to match quieter ones. Never turns anything up.")} {s.levelVolume !== false && db && tx("This song: {db}.", { db })}</div>
      </div>
      <Toggle label={tx("Even out loudness")} on={s.levelVolume !== false} onChange={(v) => updateSettings((x) => ({ ...x, levelVolume: v }))} />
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
  const checked = u?.checkedAt ? tx("Last checked {when}.", { when: new Date(u.checkedAt * 1000).toLocaleString(langTag(), { dateStyle: "medium", timeStyle: "short" }) }) : tx("Not checked yet.");
  return (
    <div className="card">
      <div className="card-head">
        <h3>{tx("Updates")}</h3>
      </div>
      <Row title={u?.newer ? tx("PalmSong {version} is out", { version: u.newer.version }) : tx("PalmSong {version}", { version: u?.version ?? "" })} sub={u?.newer ? `${tx("You have {version}.", { version: u.version })} ${u.newer.early ? tx("It's an early version.") : ""}` : checked}>
        {u?.newer ? (
          <button className="btn primary" onClick={() => setState({ updateOpen: true })}>
            <IconDownload />{" "}{tx("See what's in it")}</button>
        ) : (
          <button className="btn" disabled={busy} onClick={check}>
            {busy ? tx("Checking…") : tx("Check now")}
          </button>
        )}
      </Row>
      <Row title={tx("Look for updates")} sub={tx("Checks GitHub once a day. You choose when to install.")}>
        <Toggle label={tx("Look for updates")} on={on} onChange={(v) => updateSettings((x) => ({ ...x, lookForUpdates: v }))} />
      </Row>
      <Row title={tx("Early versions")} sub={tx("Get test versions before they're finished.")}>
        <Toggle label={tx("Early versions")} on={early} onChange={(v) => updateSettings((x) => ({ ...x, earlyVersions: v }))} />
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
        <div className="setting-title">{tx("Smaller cover art")}</div>
        <div className="setting-sub">
          {busy
            ? on
              ? tx("Shrinking covers… {done} of {total}", { done: info!.done, total: info!.total })
              : tx("Bringing back full-size covers… {done} of {total}", { done: info!.done, total: info!.total })
            : on
              ? tx("Covers are shrunk to save space. Turn off to restore them.")
              : tx("Keeps cover art at 600 px to save space. Your song files are never changed.")}
          {info && !busy && info.files > 0 && " " + tx("Covers use {size} now.", { size: size(info.bytes) })}
          {info && !busy && !on && info.keptSmall > 0 &&
            " " + txn(info.keptSmall, "{n} cover stays small: its song couldn't be read (moved, or on a drive that isn't connected).", "{n} covers stay small: their songs couldn't be read (moved, or on a drive that isn't connected).")}
        </div>
      </div>
      <Toggle label={tx("Smaller cover art")} on={on} onChange={(v) => updateSettings((x) => ({ ...x, shrinkCovers: v }))} />
    </div>
  );
}
