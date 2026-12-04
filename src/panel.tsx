// The menu-bar panel: now feeling, mode, intensity, preset, triggers,
// controller status and transport.
import { emit } from "@tauri-apps/api/event";
import { motion } from "motion/react";
import React from "react";
import ReactDOM from "react-dom/client";
import { api } from "./lib/api";
import { connect, updateParams, updateSettings, useStore } from "./lib/store";
import { PRESETS, matchPreset, type Preset, type SongFocus } from "./lib/types";
import { SONG_DEFAULTS } from "./views/SongControls";
import { Cover, Segmented, Slider, Toggle } from "./components/Controls";
import { IconBattery, IconBluetooth, IconLibrary, IconNext, IconPause, IconPlay, IconPrev, IconUsb } from "./components/Icons";
import { linkDot, linkName, linkText, onBluetooth } from "./components/LinkStatus";
import { SeekBar } from "./components/Chrome";
import { LRMeter } from "./components/Visualizer";
import { followTheme } from "./lib/theme";
import "./styles.css";

function Panel() {
  const ready = useStore((s) => s.ready);
  const player = useStore((s) => s.player);
  const device = useStore((s) => s.device);
  const settings = useStore((s) => s.settings);
  if (!ready || !settings) return <div className="panel-root" />;
  const t = player?.track;
  const p = settings.params;
  const preset = matchPreset(p.sub);
  const playing = player?.state === "playing";
  return (
    <div className="panel-root">
      <div className="panel-now">
        <Cover path={t?.cover} />
        <div style={{ minWidth: 0, flex: 1 }}>
          <div className="faint" style={{ fontSize: 10.5, textTransform: "uppercase", letterSpacing: "0.08em", fontWeight: 600 }}>
            Now feeling
          </div>
          <div className="np-title">{t?.title ?? "Nothing playing"}</div>
          <div className="np-artist">{t?.artist ?? " "}</div>
        </div>
        <LRMeter width={56} height={22} />
      </div>
      <div className="row" style={{ justifyContent: "center", gap: 6 }}>
        <button
          className="icon-btn"
          title="Choose a song"
          onClick={async () => {
            await api.openMain();
            emit("open-picker");
          }}
        >
          <IconLibrary />
        </button>
        <button className="icon-btn" onClick={() => api.transport("prev")}>
          <IconPrev />
        </button>
        <button className="play-btn" onClick={() => api.transport("toggle")}>
          {playing ? <IconPause /> : <IconPlay style={{ marginLeft: 2 }} />}
        </button>
        <button className="icon-btn" onClick={() => api.transport("next")}>
          <IconNext />
        </button>
      </div>
      <SeekBar />
      <div className="panel-section">
        <Segmented
          id="panel-mode"
          hot
          value={p.mode}
          options={[
            { value: "song", label: "Song" },
            { value: "subwoofer", label: "Subwoofer" },
            { value: "beat", label: "Beat" },
            { value: "hybrid", label: "Hybrid" },
          ]}
          onChange={(mode) => updateParams((x) => ({ ...x, mode }))}
        />
        <Slider label="Intensity" value={p.master} min={0} max={1} onChange={(v) => updateParams((x) => ({ ...x, master: v }))} />
      </div>
      {p.mode === "song" ? (
        <div className="seg-full">
          <Segmented<SongFocus>
            id="panel-focus"
            value={p.song?.focus ?? "all"}
            options={[
              { value: "all", label: "All" },
              { value: "voice", label: "Voice" },
              { value: "instrument", label: "Instr." },
              { value: "bass", label: "Bass" },
              { value: "drums", label: "Drums" },
            ]}
            onChange={(focus) => updateParams((x) => ({ ...x, song: { ...SONG_DEFAULTS, ...x.song, focus } }))}
          />
        </div>
      ) : (
      <div className="panel-presets">
        {(Object.keys(PRESETS) as Preset[]).map((name) => (
          <button key={name} className={preset === name ? "on" : ""} onClick={() => updateParams((x) => ({ ...x, sub: { ...PRESETS[name], mono: x.sub.mono } }))}>
            {preset === name && <motion.div layoutId="panel-preset" className="pill" transition={{ type: "spring", stiffness: 500, damping: 38 }} />}
            <span>{name[0].toUpperCase() + name.slice(1)}</span>
          </button>
        ))}
      </div>
      )}
      <div className="panel-row">
        <span className="slider-label">Adaptive triggers</span>
        <Toggle
          on={settings.triggers.mode !== "off"}
          onChange={(on) => updateSettings((x) => ({ ...x, triggers: { ...x.triggers, mode: on ? "both" : "off" } }))}
        />
      </div>
      <div className="panel-foot">
        <div className="row" style={{ gap: 6, color: "var(--text-2)", fontSize: 12 }}>
          <span className={linkDot(device)} title={linkText(device)} />
          {device?.connected ? (
            <>
              {onBluetooth(device) ? <IconBluetooth style={{ width: 14, height: 14 }} /> : <IconUsb style={{ width: 14, height: 14 }} />}
              {linkName(device)}
              <IconBattery level={device.battery ?? 0} style={{ width: 18, height: 18, marginLeft: 6 }} />
              {device.battery ?? "–"}%
            </>
          ) : (
            "No controller"
          )}
        </div>
        <button className="btn small" onClick={() => api.openMain()}>
          Open app
        </button>
      </div>
    </div>
  );
}

async function start() {
  followTheme();
  if (import.meta.env.DEV && !("__TAURI_INTERNALS__" in window)) {
    (await import("./lib/devmock")).installMock();
  }
  ReactDOM.createRoot(document.getElementById("root")!).render(
    <React.StrictMode>
      <Panel />
    </React.StrictMode>,
  );
  connect();
}

start();
