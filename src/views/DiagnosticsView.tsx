import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { updateSettings, useStore } from "../lib/store";
import type { Diagnostics, TestRoute } from "../lib/types";
import { Segmented, Toggle } from "../components/Controls";
import { linkName, needsFullScreen, onBluetooth } from "../components/LinkStatus";
import { IconBolt, IconLight, IconPulse, IconRefresh, IconWave } from "../components/Icons";

const TESTS = [
  { id: "left-pulse", label: "Left pulse", icon: IconBolt },
  { id: "right-pulse", label: "Right pulse", icon: IconBolt },
  { id: "sweep", label: "Sweep 20–400 Hz", icon: IconWave },
  { id: "beat-120", label: "Beat 120 BPM", icon: IconPulse },
  { id: "bass-loop", label: "Bass loop", icon: IconWave },
];

export function DiagnosticsView() {
  const device = useStore((s) => s.device);
  const player = useStore((s) => s.player);
  const settings = useStore((s) => s.settings);
  const [diag, setDiag] = useState<Diagnostics | null>(null);
  const [route, setRoute] = useState<TestRoute>("audio");
  const refresh = () => api.diagnostics().then(setDiag);
  useEffect(() => {
    refresh();
  }, []);
  const bluetooth = onBluetooth(device);
  const st = player?.stats;
  if (!settings) return null;

  return (
    <div className="col" style={{ gap: 16 }}>
      <div className="row" style={{ justifyContent: "space-between", alignItems: "flex-end" }}>
        <div>
          <h1>Diagnostics</h1>
          <div className="muted" style={{ marginTop: 4 }}>
            Everything the hardware check does, plus a switch for the haptics path.
          </div>
        </div>
        <button className="btn" onClick={refresh}>
          <IconRefresh /> Refresh
        </button>
      </div>

      <div className="grid-2">
        <div className="card">
          <div className="card-head">
            <h3>Controller</h3>
            <span className={`badge ${device?.connected ? "ok" : "bad"}`}>{device?.connected ? `Connected (${linkName(device)})` : "Not found"}</span>
          </div>
          <dl className="kv">
            <dt>Product</dt>
            <dd>{device?.product ?? "–"}{device?.edge ? " (Edge)" : ""}</dd>
            <dt>Battery</dt>
            <dd>{device?.battery != null ? `${device.battery}% · ${device.charging}` : "–"}</dd>
            <dt>Firmware</dt>
            <dd>{device?.firmware ?? "–"}</dd>
            <dt>Input reports</dt>
            <dd>{device?.connected ? `${Math.round(device.reports_per_sec)} / s` : "–"}</dd>
            <dt>Audio device</dt>
            <dd>{bluetooth ? "None over Bluetooth" : device?.audio_device ? `${device.audio_device} · ${device.audio_channels} ch` : "–"}</dd>
            <dt>Haptic stream</dt>
            <dd>{!device?.haptic_stream ? (needsFullScreen(device) ? "Simple rumble, until the app is full screen" : "Not running") : bluetooth ? "Running (Bluetooth, 3 kHz)" : "Running (channels 3/4, 48 kHz)"}</dd>
            <dt>Rumble curve</dt>
            <dd>{device?.rumble_v2 ? "v2 (firmware 2.24+)" : "v1"}</dd>
          </dl>
          {device?.error && <div className="err-text" style={{ marginTop: 10 }}>{device.error}</div>}
          <div className="row" style={{ marginTop: 14 }}>
            <button className="btn small" disabled={!device?.connected} title={device?.connected ? undefined : "Connect the controller first"} onClick={() => api.deviceBlink()}>
              <IconLight /> Blink lightbar
            </button>
          </div>
        </div>

        <div className="card">
          <div className="card-head">
            <h3>Haptics path</h3>
          </div>
          <div className="col" style={{ gap: 12 }}>
            <Segmented
              id="path"
              value={settings.hapticsPath}
              options={[
                { value: "audio", label: "HD audio (ch 3/4)" },
                { value: "rumble", label: "Rumble (HID)" },
                { value: "off", label: "Off" },
              ]}
              onChange={(p) => updateSettings((s) => ({ ...s, hapticsPath: p }))}
            />
            <div className="faint" style={{ fontSize: 12, lineHeight: 1.45 }}>
              HD audio drives the voice coils with the full signal and is the default. Rumble is a fallback that sends a
              coarse motor level over HID; use it if HD audio doesn't work on your Mac. Over Bluetooth,
              HD needs the app in full screen; in a window you get rumble.
            </div>
            <div className="setting" style={{ padding: "6px 0", border: "none" }}>
              <div className="setting-text">
                <div className="setting-title">Firmware low-pass filter</div>
                <div className="setting-sub">Smooths the coils; softer, less detail.</div>
              </div>
              <Toggle on={settings.lowpass} onChange={(v) => updateSettings((s) => ({ ...s, lowpass: v }))} />
            </div>
          </div>
        </div>
      </div>

      <div className="card">
        <div className="card-head">
          <h3>Test signals</h3>
          <Segmented
            id="route"
            value={route}
            options={[
              { value: "audio", label: "Voice coils" },
              { value: "rumble", label: "Rumble" },
              { value: "front", label: "Speaker (ch 1/2)" },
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
              title={device?.connected ? undefined : "Connect the controller to run this test"}
              onClick={() => api.deviceTest(t.id, route)}
            >
              <t.icon />
              {t.label}
            </button>
          ))}
        </div>
        {!device?.connected && (
          <div className="notice" style={{ marginTop: 10 }}>
            No controller found. Connect it with a USB-C data cable or over Bluetooth to run these tests.
          </div>
        )}
        <div className="faint" style={{ fontSize: 12, marginTop: 10 }}>
          Left then right pulse should land on the matching grip. "Speaker" plays on channels 1/2 to prove the channel map; you'll hear it from the controller (cable only).
        </div>
      </div>

      <div className="grid-2">
        <div className="card">
          <div className="card-head">
            <h3>Engine</h3>
          </div>
          <dl className="kv">
            <dt>Music output</dt>
            <dd>{st?.music_device ?? "–"} · {st ? `${st.music_rate / 1000} kHz` : ""}</dd>
            <dt>Music underruns</dt>
            <dd>{st?.music_underruns ?? 0}</dd>
            <dt>Haptic underruns</dt>
            <dd>{st?.haptic_underruns ?? 0}</dd>
            <dt>Sync error</dt>
            <dd>{st ? `${st.sync_error_ms.toFixed(2)} ms` : "–"}</dd>
            <dt>Clock drift</dt>
            <dd>{st ? `${st.drift_ppm.toFixed(0)} ppm` : "–"}</dd>
            <dt>Resyncs</dt>
            <dd>{st?.resyncs ?? 0}</dd>
            <dt>Haptic offset</dt>
            <dd>{settings.offsetMs.toFixed(0)} ms</dd>
          </dl>
        </div>
        <div className="card">
          <div className="card-head">
            <h3>HID devices</h3>
          </div>
          {diag?.hidError && <div className="err-text">{diag.hidError}</div>}
          {diag && diag.hid.length === 0 && <div className="faint">No controller on HID. Check that the cable carries data, or that Bluetooth is connected.</div>}
          <table className="devices">
            <tbody>
              {diag?.hid.map((h) => (
                <tr key={h.path}>
                  <td>{h.product ?? "Controller"}</td>
                  <td className="tabular">{h.productId}</td>
                  <td>{h.link}</td>
                  <td className="faint">if {h.interface}</td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </div>

      <div className="card">
        <div className="card-head">
          <h3>Core Audio outputs</h3>
        </div>
        <table className="devices">
          <thead>
            <tr>
              <th>Device</th>
              <th>Channels</th>
              <th>Rates</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {diag?.audio.map((a) => (
              <tr key={a.name}>
                <td style={{ fontWeight: 560 }}>{a.name}</td>
                <td className="tabular">{a.maxChannels}</td>
                <td className="tabular faint">{a.rates.join(", ")} Hz</td>
                <td style={{ textAlign: "right" }}>
                  {a.isDefault && <span className="badge">System output</span>} {a.isController && <span className="badge hot">Controller</span>}
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
