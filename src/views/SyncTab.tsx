// Settings, Sync: line up what you feel with what you hear. Every sound output
// has its own values, because wireless headphones are later than speakers.
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { songPlaying, updateSettings, useStore } from "../lib/store";
import { Slider } from "../components/Controls";
import { IconPause, IconPlay, IconSpeaker } from "../components/Icons";
import { num, tx } from "../i18n";

const ms = (v: number) => tx("{n} ms", { n: `${v > 0 ? "+" : ""}${Math.round(v)}` });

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
        <div className="setting-title">{tx("These values are for {name}", { name: outputs[now].name })}</div>
        <div className="setting-sub">{tx("Saved separately for each speaker or headphones.")}{others.length > 0 && " " + tx("Also remembered: {list}.", { list: others.map(([, o]) => `${o.name} (${ms(o.offsetMs)})`).join(", ") })}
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
          <h3>{tx("Haptic sync")}</h3>
          <span className="badge hot tabular">{ms(s.offsetMs)}</span>
        </div>
        <div className="col" style={{ gap: 14 }}>
          <div className="muted" style={{ lineHeight: 1.5 }}>{tx("Start the clicks and move the slider until each thump matches its click. Thump too early: move right. Too late: move left.")}</div>
          <div className="row">
            <button
              className="btn primary"
              onClick={() => {
                if (!clicks) api.calibrationStart(100);
                setRunning(!clicks);
              }}
            >
              {clicks ? <IconPause /> : <IconPlay />} {clicks ? tx("Stop click track") : tx("Start click track")}
            </button>
            <button className="btn" onClick={() => setOffset(s.offsetMs - 5)}>{ms(-5)}</button>
            <button className="btn" onClick={() => setOffset(s.offsetMs + 5)}>{ms(5)}</button>
            <button className="btn" onClick={() => setOffset(0)}>{tx("Reset")}</button>
          </div>
          <Slider label={tx("Haptic offset")} value={s.offsetMs} min={-300} max={300} step={1} format={ms} onChange={setOffset} />
        </div>
      </div>
      <div className="card">
        <div className="card-head">
          <h3>{tx("Play along")}</h3>
          <span className="badge hot tabular">{ms(s.game.timingMs)}</span>
        </div>
        <div className="col" style={{ gap: 14 }}>
          <div className="muted" style={{ lineHeight: 1.5 }}>
            {Math.abs(s.game.timingMs) < 1
              ? tx("No setup needed. PalmSong learns your timing as you play.")
              : s.game.timingMs > 0
                ? tx("You usually press {ms} ms late with this sound output. PalmSong adjusts for this.", { ms: Math.round(s.game.timingMs) })
                : tx("You usually press {ms} ms early with this sound output. PalmSong adjusts for this.", { ms: Math.round(-s.game.timingMs) })}
          </div>
          <div className="row">
            <button className="btn" disabled={s.game.timingMs === 0} onClick={() => updateSettings((x) => ({ ...x, game: { ...x.game, timingMs: 0 } }))}>{tx("Forget it")}</button>
          </div>
          <Slider
            label={tx("Speed of the notes")}
            value={s.game.scrollSpeed}
            min={0.6}
            max={1.8}
            step={0.1}
            format={(v) => `${num(v, 1)}×`}
            onChange={(v) => updateSettings((x) => ({ ...x, game: { ...x.game, scrollSpeed: Math.round(v * 10) / 10 } }))}
          />
        </div>
      </div>
    </div>
  );
}
