// The menu-bar panel: now feeling, mode, intensity, preset, triggers,
// the stage (controller, Score or Glow, shared with Feel), the line being
// sung, controller status and transport.
import { emit } from "@tauri-apps/api/event";
import { MotionConfig, motion } from "motion/react";
import React from "react";
import ReactDOM from "react-dom/client";
import { api } from "./lib/api";
import { connect, updateParams, updateSettings, useStore } from "./lib/store";
import { PRESETS, matchPreset, type Preset, type SongFocus } from "./lib/types";
import { SONG_DEFAULTS } from "./views/SongControls";
import { Segmented, Slider, Toggle } from "./components/Controls";
import { IconBattery, IconBluetooth, IconLibrary, IconListen, IconUsb } from "./components/Icons";
import { linkDot, linkName, linkText, onBluetooth } from "./components/LinkStatus";
import { NowCover, TimeLine, TransportButtons } from "./components/Chrome";
import { feltMode, listenLine, listenTitle, startListening } from "./lib/listen";
import { LRMeter } from "./components/Visualizer";
import { Stage } from "./components/Stage";
import { NowLyricLine } from "./components/Lyrics";
import { followTheme } from "./lib/theme";
import "./styles/index.css";

function Panel() {
  const ready = useStore((s) => s.ready);
  const player = useStore((s) => s.player);
  const other = useStore((s) => s.other);
  const device = useStore((s) => s.device);
  const settings = useStore((s) => s.settings);
  const canListen = useStore((s) => s.canListen);
  const mode = useStore(feltMode);
  if (!ready || !settings) return <div className="panel-root" />;
  const t = player?.track;
  const p = settings.params;
  const preset = matchPreset(p.sub);
  const live = player?.listening;
  return (
    <div className="panel-root">
      <div className="panel-now">
        <NowCover />
        <div style={{ minWidth: 0, flex: 1 }}>
          <div className="faint" style={{ fontSize: 10.5, textTransform: "uppercase", letterSpacing: "0.08em", fontWeight: 600 }}>
            Now feeling
          </div>
          <div className="np-title">{live ? listenTitle(live, other) : (t?.title ?? "Nothing playing")}</div>
          <div className="np-artist">{live ? listenLine(live, other) : t ? <NowLyricLine always fallback={t.artist ?? "Unknown artist"} /> : " "}</div>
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
        <TransportButtons />
        {canListen && (
          <button
            className={`icon-btn ${live ? "live" : ""}`}
            title={live ? "Stop listening" : "Feel what other apps play"}
            onClick={() => (live ? api.listenStop() : startListening())}
          >
            <IconListen />
          </button>
        )}
      </div>
      <TimeLine />
      <div className="panel-section">
        <Segmented
          id="panel-mode"
          hot
          value={mode}
          options={[
            ...(live ? [] : [{ value: "song" as const, label: "Song" }]),
            { value: "subwoofer", label: "Subwoofer" },
            { value: "beat", label: "Beat" },
            { value: "hybrid", label: "Hybrid" },
          ]}
          onChange={(mode) => updateParams((x) => ({ ...x, mode }))}
        />
        <Slider label="Intensity" value={p.master} min={0} max={1} onChange={(v) => updateParams((x) => ({ ...x, master: v }))} />
      </div>
      {mode === "song" ? (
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
          label="Adaptive triggers"
          on={settings.triggers.mode !== "off"}
          onChange={(on) => updateSettings((x) => ({ ...x, triggers: { ...x.triggers, mode: on ? "both" : "off" } }))}
        />
      </div>
      <div className="panel-controller">
        <Stage songMode={mode === "song"} />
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
      <MotionConfig reducedMotion="user">
        <Panel />
      </MotionConfig>
    </React.StrictMode>,
  );
  connect();
}

start();
