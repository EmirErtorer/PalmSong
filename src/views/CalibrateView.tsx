import { invoke } from "@tauri-apps/api/core";
import { useState } from "react";
import { songPlaying, updateSettings, useStore } from "../lib/store";
import { Slider } from "../components/Controls";
import { IconPause, IconPlay } from "../components/Icons";
import { GameCalibration } from "./GameView";

export function CalibrateView() {
  const s = useStore((st) => st.settings);
  const player = useStore((st) => st.player);
  const [running, setRunning] = useState(false);
  if (!s) return null;
  const playingClicks = running && songPlaying(player) && !player?.track;
  const setOffset = (v: number) => updateSettings((x) => ({ ...x, offsetMs: Math.round(Math.max(-300, Math.min(300, v))) }));

  return (
    <div className="col" style={{ gap: 16, maxWidth: 820 }}>
      <div>
        <h1>Calibrate</h1>
        <div className="muted" style={{ marginTop: 4 }}>
          Line up what you feel with what you hear. Headphones and AirPods add delay, so calibrate for the output you use.
        </div>
      </div>

      <div className="card">
        <div className="card-head">
          <h3>Haptic sync</h3>
          <span className="badge hot tabular">{s.offsetMs > 0 ? "+" : ""}{s.offsetMs} ms</span>
        </div>
        <div className="col" style={{ gap: 14 }}>
          <div className="muted" style={{ lineHeight: 1.5 }}>
            Start the click track, hold the controller, and move the slider until each thump lands exactly on the click you hear.
            If the thump comes first, move right (later). If it trails, move left.
          </div>
          <div className="row">
            <button
              className="btn primary"
              onClick={() => {
                if (playingClicks) {
                  invoke("calibration_stop");
                  setRunning(false);
                } else {
                  invoke("calibration_start", { bpm: 100 });
                  setRunning(true);
                }
              }}
            >
              {playingClicks ? <IconPause /> : <IconPlay />} {playingClicks ? "Stop click track" : "Start click track"}
            </button>
            <button className="btn" onClick={() => setOffset(s.offsetMs - 5)}>
              −5 ms
            </button>
            <button className="btn" onClick={() => setOffset(s.offsetMs + 5)}>
              +5 ms
            </button>
            <button className="btn" onClick={() => setOffset(0)}>
              Reset
            </button>
          </div>
          <Slider
            label="Haptic offset"
            value={s.offsetMs}
            min={-300}
            max={300}
            step={1}
            format={(v) => `${v > 0 ? "+" : ""}${Math.round(v)} ms`}
            onChange={setOffset}
          />
        </div>
      </div>

      <GameCalibration />
    </div>
  );
}
