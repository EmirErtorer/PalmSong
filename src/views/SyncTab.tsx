// Settings, Sync: line up what you feel with what you hear. Every sound output
// has its own values, because wireless headphones are later than speakers.
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { songPlaying, updateSettings, useStore } from "../lib/store";
import { Slider } from "../components/Controls";
import { IconPause, IconPlay, IconSpeaker } from "../components/Icons";

const ms = (v: number) => `${v > 0 ? "+" : ""}${Math.round(v)} ms`;

function Outputs() {
  const outputs = useStore((s) => s.settings!.outputs);
  const now = useStore((s) => s.settings!.output);
  const others = Object.entries(outputs)
    .filter(([id]) => id !== now)
    .sort((a, b) => a[1].name.localeCompare(b[1].name));
  if (!outputs[now]) return null;
  return (
    <div className="card outputs">
      <IconSpeaker />
      <div>
        <div className="setting-title">These values are for {outputs[now].name}</div>
        <div className="setting-sub">
          PalmSong remembers them for each sound output and changes them by itself when you switch.
          {others.length > 0 && ` Also remembered: ${others.map(([, o]) => `${o.name} (${ms(o.offsetMs)})`).join(", ")}.`}
        </div>
      </div>
    </div>
  );
}

export function SyncTab() {
  const s = useStore((st) => st.settings)!;
  const player = useStore((st) => st.player);
  const [running, setRunning] = useState(false);
  const clicks = running && songPlaying(player) && !player?.track;
  const setOffset = (v: number) => updateSettings((x) => ({ ...x, offsetMs: Math.round(Math.max(-300, Math.min(300, v))) }));
  // The clicks end with the page.
  useEffect(() => {
    if (!running) return;
    return () => {
      api.calibrationStop();
    };
  }, [running]);

  return (
    <div className="settings-cols">
      <Outputs />
      <div className="card">
        <div className="card-head">
          <h3>Haptic sync</h3>
          <span className="badge hot tabular">{ms(s.offsetMs)}</span>
        </div>
        <div className="col" style={{ gap: 14 }}>
          <div className="muted" style={{ lineHeight: 1.5 }}>
            Start the click track, hold the controller, and move the slider until each thump lands exactly on the click you hear. If the thump comes
            first, move right (later). If it trails, move left.
          </div>
          <div className="row">
            <button
              className="btn primary"
              onClick={() => {
                if (!clicks) api.calibrationStart(100);
                setRunning(!clicks);
              }}
            >
              {clicks ? <IconPause /> : <IconPlay />} {clicks ? "Stop click track" : "Start click track"}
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
          <Slider label="Haptic offset" value={s.offsetMs} min={-300} max={300} step={1} format={ms} onChange={setOffset} />
        </div>
      </div>
      <div className="card">
        <div className="card-head">
          <h3>Play along</h3>
          <span className="badge hot tabular">{ms(s.game.timingMs)}</span>
        </div>
        <div className="col" style={{ gap: 14 }}>
          <div className="muted" style={{ lineHeight: 1.5 }}>
            {Math.abs(s.game.timingMs) < 1
              ? "Nothing to set here. Everybody presses a little early or late; PalmSong learns how much while you play and counts it in."
              : `You usually press ${Math.abs(Math.round(s.game.timingMs))} ms ${s.game.timingMs > 0 ? "late" : "early"} with this sound output. PalmSong learned that while you played and counts it in.`}
          </div>
          <div className="row">
            <button className="btn" disabled={s.game.timingMs === 0} onClick={() => updateSettings((x) => ({ ...x, game: { ...x.game, timingMs: 0 } }))}>
              Forget it
            </button>
          </div>
          <Slider
            label="Speed of the notes"
            value={s.game.scrollSpeed}
            min={0.6}
            max={1.8}
            step={0.1}
            format={(v) => `${v.toFixed(1)}×`}
            onChange={(v) => updateSettings((x) => ({ ...x, game: { ...x.game, scrollSpeed: Math.round(v * 10) / 10 } }))}
          />
        </div>
      </div>
    </div>
  );
}
