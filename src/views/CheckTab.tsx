// Settings, Check: is everything working, and what to do if not. Details: what's under it.
import { useEffect, useState, type ReactNode } from "react";
import { api } from "../lib/api";
import { LOW_BATTERY, setStatus, updateSettings, useStore } from "../lib/store";
import type { Diagnostics, TestRoute } from "../lib/types";
import { Controller3D } from "../components/Controller3D";
import { Segmented, Toggle } from "../components/Controls";
import { LinkHint, linkName, needsFullScreen, onBluetooth } from "../components/LinkStatus";
import { IconBolt, IconCheck, IconLight, IconPulse, IconRefresh, IconWave } from "../components/Icons";
import { fromRust, num, percent, tx } from "../i18n";
import { bluetoothSettings, isMac, os } from "../lib/os";

const TESTS = [
  { id: "left-pulse", label: tx("Left pulse"), icon: IconBolt },
  { id: "right-pulse", label: tx("Right pulse"), icon: IconBolt },
  { id: "sweep", label: tx("Sweep 20–400 Hz"), icon: IconWave },
  { id: "beat-120", label: tx("Beat 120 BPM"), icon: IconPulse },
  { id: "bass-loop", label: tx("Bass loop"), icon: IconWave },
];

type Mark = "on" | "warn" | "";

function Check({ mark, title, children }: { mark: Mark; title: string; children?: ReactNode }) {
  return (
    <div className="setting">
      {mark === "on" ? <IconCheck className="check ok" aria-label={tx("Fine")} /> : <span className={`check ${mark || "no"}`}>!</span>}
      <div className="setting-text">
        <div className="setting-title">{title}</div>
        {children && <div className="setting-sub">{children}</div>}
      </div>
    </div>
  );
}

function Checks() {
  const d = useStore((s) => s.device);
  const output = useStore((s) => s.player?.stats.music_device);
  const model = useStore((s) => s.model);
  const canListen = useStore((s) => s.canListen);
  const low = d?.battery != null && d.battery <= LOW_BATTERY && d.charging === "discharging";
  return (
    <div className="card checks">
      <div className="card-head">
        <h3>{tx("Is everything working?")}</h3>
      </div>
      {!d?.connected ? (
        <Check mark="" title={tx("No controller")}>{tx("Use a USB-C data cable; some cables only charge. For Bluetooth, hold Create and the PS button until the light blinks fast, then pick it in {place}.", { place: bluetoothSettings })}</Check>
      ) : (
        <>
          <Check mark="on" title={tx("{controller} connected over {link}", { controller: d.product ?? tx("Controller"), link: linkName(d) })}>
            {fromRust(d.error)}
          </Check>
          {d.haptic_stream ? (
            <Check mark="on" title={tx("Full haptics")} />
          ) : d.path === "audio" ? (
            <Check mark="warn" title={needsFullScreen(d) ? tx("Simple rumble") : tx("Waiting for the controller's sound channel")}>
              {needsFullScreen(d)
                ? tx("Over Bluetooth, full haptics need PalmSong in full screen. Over the cable they always work.")
                : tx("If this stays, unplug the controller and plug it in again.")}
            </Check>
          ) : (
            <Check mark="warn" title={d.path === "off" ? tx("Haptics are turned off") : tx("Rumble only")}>{tx("You chose this on the Details tab. Choose HD audio there to feel everything.")}</Check>
          )}
          {d.battery != null && (
            <Check mark={low ? "warn" : "on"} title={tx("Battery at {left}", { left: percent(d.battery / 100) })}>
              {low && tx("Plug it in soon.")}
            </Check>
          )}
        </>
      )}
      <Check mark={output ? "on" : "warn"} title={output ? tx("Sound output found") : tx("No sound output")}>
        {!output && (isMac ? tx("Choose one in the Mac's sound settings, then open PalmSong again.") : tx("Choose one in the system's sound settings, then open PalmSong again."))}
      </Check>
      <Check mark={model?.installed ? "on" : "warn"} title={model?.installed ? tx("Song mode is ready") : tx("Song mode needs a one-time download")}>
        {!model?.installed && tx("{size} MB. Choose Song mode on the Feel page to start it.", { size: Math.round(model?.sizeMb ?? 166) })}
      </Check>
      {!canListen && (
        <Check mark="warn" title={tx("Can't feel other apps")}>{isMac ? tx("This needs macOS 14.2 or newer.") : os === "windows" ? tx("This needs Windows 11 or Windows 10 build 20348.") : tx("This needs PipeWire or PulseAudio (pactl and parec).")}{" "}{tx("Songs from your library work.")}</Check>
      )}
    </div>
  );
}

/** The controller as it's held now, with a pulse for each hand. */
function FeelIt() {
  const d = useStore((s) => s.device);
  const test = (id: string) => api.deviceTest(id, d?.haptic_stream ? "audio" : "rumble");
  return (
    <div className="card feel-it">
      <div className="card-head">
        <h3>{tx("Can you feel it?")}</h3>
      </div>
      <div className="stage-controller">
        <Controller3D />
      </div>
      <div className="row" dir="ltr">
        <button className="btn" disabled={!d?.connected} onClick={() => test("left-pulse")}>{tx("Left hand")}</button>
        <button className="btn" disabled={!d?.connected} onClick={() => api.deviceBlink()}>
          <IconLight />{" "}{tx("Light")}</button>
        <button className="btn" disabled={!d?.connected} onClick={() => test("right-pulse")}>{tx("Right hand")}</button>
      </div>
      <div className="faint">
        {d?.connected
          ? tx("Each side pulses three times. Nothing? Try Rumble on Details.")
          : tx("Connect the controller to try it.")}
      </div>
    </div>
  );
}

/** What the controller says about its battery. */
const CHARGING: Record<string, string> = { charging: tx("charging"), discharging: tx("not charging"), full: tx("full") };

export function CheckTab() {
  return (
    <>
      <LinkHint />
      <div className="settings-cols">
        <Checks />
        <FeelIt />
      </div>
    </>
  );
}

/** The controller, the haptics path, test signals, the engine and the devices it sees. */
export function DetailsTab() {
  const device = useStore((s) => s.device);
  const player = useStore((s) => s.player);
  const settings = useStore((s) => s.settings);
  const [diag, setDiag] = useState<Diagnostics | null>(null);
  const [route, setRoute] = useState<TestRoute>("audio");
  const refresh = () => api.diagnostics().then(setDiag);
  useEffect(() => {
    refresh();
    // The counters here go up while nothing else changes.
    const t = setInterval(() => api.status().then(setStatus), 1000);
    return () => clearInterval(t);
  }, []);
  const bluetooth = onBluetooth(device);
  const st = player?.stats;
  if (!settings) return null;

  return (
    <div className="settings-cols">
      <div className="col">
        <div className="card">
          <div className="card-head">
            <h3>{tx("Controller")}</h3>
            <span className={`badge ${device?.connected ? "ok" : "bad"}`}>{device?.connected ? tx("Connected ({link})", { link: linkName(device) }) : tx("Not found")}</span>
          </div>
          <dl className="kv">
            <dt>{tx("Product")}</dt>
            <dd>{device?.product ?? "–"}{device?.edge ? " (Edge)" : ""}</dd>
            <dt>{tx("Battery")}</dt>
            <dd>{device?.battery != null ? `${device.battery}% · ${CHARGING[device.charging ?? ""] ?? device.charging}` : "–"}</dd>
            <dt>{tx("Firmware")}</dt>
            <dd>{device?.firmware ?? "–"}</dd>
            <dt>{tx("Input reports")}</dt>
            <dd>{device?.connected ? `${Math.round(device.reports_per_sec)} / s` : "–"}</dd>
            <dt>{tx("Audio device")}</dt>
            <dd>{bluetooth ? tx("None over Bluetooth") : device?.audio_device ? `${device.audio_device} · ${device.audio_channels} ch` : "–"}</dd>
            <dt>{tx("Haptic stream")}</dt>
            <dd>{!device?.haptic_stream ? (needsFullScreen(device) ? tx("Simple rumble, until the app is full screen") : tx("Not running")) : bluetooth ? tx("Running (Bluetooth, 3 kHz)") : tx("Running (channels 3/4, 48 kHz)")}</dd>
            <dt>{tx("Rumble curve")}</dt>
            <dd>{device?.rumble_v2 ? "v2 (firmware 2.24+)" : "v1"}</dd>
          </dl>
          {device?.error && <div className="err-text" style={{ marginTop: 10 }}>{fromRust(device.error)}</div>}
        </div>

        <div className="card">
          <div className="card-head">
            <h3>{tx("Engine")}</h3>
          </div>
          <dl className="kv">
            <dt>{tx("Music output")}</dt>
            <dd>{st?.music_device ?? "–"} · {st ? `${st.music_rate / 1000} kHz` : ""}</dd>
            <dt>{tx("Underruns")}</dt>
            <dd>{tx("music {music} · haptics {haptics}", { music: st?.music_underruns ?? 0, haptics: st?.haptic_underruns ?? 0 })}</dd>
            <dt>{tx("Sync")}</dt>
            <dd>{st ? tx("{ms} ms off · {ppm} ppm drift · {n} resyncs", { ms: num(st.sync_error_ms, 2), ppm: num(Math.round(st.drift_ppm)), n: st.resyncs }) : "–"}</dd>
          </dl>
        </div>
        <div className="card">
          <div className="card-head">
            <h3>{tx("Core Audio outputs")}</h3>
          </div>
          <table className="devices">
            <thead>
              <tr>
                <th>{tx("Device")}</th>
                <th>{tx("Channels")}</th>
                <th>{tx("Rates")}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {diag?.audio.map((a) => (
                <tr key={a.name}>
                  <td style={{ fontWeight: 560 }}>{a.name}</td>
                  <td className="tabular">{a.maxChannels}</td>
                  <td className="tabular faint">{`${a.rates.join(", ")} Hz`}</td>
                  <td style={{ textAlign: "end" }}>
                    {a.isDefault && <span className="badge">{tx("System output")}</span>} {a.isController && <span className="badge hot">{tx("Controller")}</span>}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
      <div className="col">
        <div className="card">
          <div className="card-head">
            <h3>{tx("Haptics path")}</h3>
          </div>
          <div className="col" style={{ gap: 12 }}>
            <Segmented
              id="path"
              value={settings.hapticsPath}
              options={[
                { value: "audio", label: tx("HD audio (ch 3/4)") },
                { value: "rumble", label: tx("Rumble (HID)") },
                { value: "off", label: tx("Off") },
              ]}
              onChange={(p) => updateSettings((s) => ({ ...s, hapticsPath: p }))}
            />
            <div className="faint" style={{ fontSize: 12, lineHeight: 1.45 }}>{tx("HD audio feels best. Use Rumble if it doesn't work.")} {isMac ? tx("Over Bluetooth, HD needs full screen.") : tx("Over Bluetooth, HD needs a good connection.")}</div>
            <div className="setting" style={{ padding: "6px 0", border: "none" }}>
              <div className="setting-text">
                <div className="setting-title">{tx("Firmware low-pass filter")}</div>
                <div className="setting-sub">{tx("Smooths the coils; softer, less detail.")}</div>
              </div>
              <Toggle label={tx("Firmware low-pass filter")} on={settings.lowpass} onChange={(v) => updateSettings((s) => ({ ...s, lowpass: v }))} />
            </div>
          </div>
        </div>
        <div className="card">
          <div className="card-head">
            <h3>{tx("Test signals")}</h3>
            <Segmented
              id="route"
              value={route}
              options={[
                { value: "audio", label: tx("Voice coils") },
                { value: "rumble", label: tx("Rumble") },
                { value: "front", label: tx("Speaker (ch 1/2)") },
              ]}
              onChange={setRoute}
            />
          </div>
          <div className="test-grid">
            {TESTS.map((t) => (
              <button
                key={t.id}
                className={`test-btn ${device?.test_playing === t.id ? "playing" : ""}`}
                disabled={!device?.connected || (bluetooth && route === "front")}
                title={device?.connected ? undefined : tx("Connect the controller to run this test")}
                onClick={() => api.deviceTest(t.id, route)}
              >
                <t.icon />
                {t.label}
              </button>
            ))}
          </div>
          {!device?.connected && (
            <div className="notice" style={{ marginTop: 10 }}>{tx("No controller found. Connect it with a USB-C data cable or over Bluetooth to run these tests.")}</div>
          )}
          <div className="faint" style={{ fontSize: 12, marginTop: 10 }}>{tx("Left then right pulse should land on the matching grip. \"Speaker\" plays on channels 1/2 to prove the channel map; you'll hear it from the controller (cable only).")}</div>
        </div>
        <div className="card">
          <div className="card-head">
            <h3>{tx("HID devices")}</h3>
            <button className="btn small" onClick={refresh}>
              <IconRefresh />{" "}{tx("Refresh")}</button>
          </div>
          {diag?.hidError && <div className="err-text">{diag.hidError}</div>}
          {diag && diag.hid.length === 0 && <div className="faint">{tx("No controller on HID. Check that the cable carries data, or that Bluetooth is connected.")}</div>}
          <table className="devices">
            <tbody>
              {diag?.hid.map((h) => (
                <tr key={h.path}>
                  <td>{h.product ?? tx("Controller")}</td>
                  <td className="tabular">{h.productId}</td>
                  <td>{h.link === "Usb" ? "USB" : h.link}</td>
                  <td className="faint">{`if ${h.interface}`}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>
    </div>
  );
}
