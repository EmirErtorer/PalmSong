// Scrolling lanes of what is being felt: sub, bass, kick, and the actuator
// output. Canvas only; reads the shared meter object every frame.
import { useRef } from "react";
import { getState, meters } from "../lib/store";
import { useFrame } from "./Controls";

type LaneKey = "sub" | "bass" | "kick" | "voice" | "instrument" | "drums";
const LANES: { key: LaneKey; label: string; colors: [string, string] }[] = [
  { key: "sub", label: "SUB", colors: ["#7c3aed", "#a855f7"] },
  { key: "bass", label: "BASS", colors: ["#c026d3", "#ec4899"] },
  { key: "kick", label: "KICK", colors: ["#f43f5e", "#fb923c"] },
];
/** Song mode shows its own layers. */
const SONG_LANES: { key: LaneKey; label: string; colors: [string, string] }[] = [
  { key: "voice", label: "VOICE", colors: ["#f59e0b", "#fbbf24"] },
  { key: "instrument", label: "INSTR.", colors: ["#0d9488", "#2dd4bf"] },
  { key: "bass", label: "BASS", colors: ["#c026d3", "#ec4899"] },
  { key: "drums", label: "DRUMS", colors: ["#f43f5e", "#fb923c"] },
];

const HISTORY = 600;

export function Visualizer() {
  const canvas = useRef<HTMLCanvasElement>(null);
  const hist = useRef({
    sub: new Float32Array(HISTORY),
    bass: new Float32Array(HISTORY),
    kick: new Float32Array(HISTORY),
    voice: new Float32Array(HISTORY),
    instrument: new Float32Array(HISTORY),
    drums: new Float32Array(HISTORY),
    out: new Float32Array(HISTORY),
    head: 0,
    acc: 0,
  });

  useFrame((dt) => {
    const c = canvas.current;
    if (!c) return;
    const h = hist.current;
    const m = meters.smooth;
    // 120 samples per second of history regardless of frame rate.
    h.acc += dt * 120;
    while (h.acc >= 1) {
      h.acc -= 1;
      h.sub[h.head] = Math.min(1, m.sub * 1.4);
      h.bass[h.head] = Math.min(1, m.bass * 1.6);
      h.kick[h.head] = Math.min(1, m.kick);
      h.voice[h.head] = Math.min(1, m.voice * 2.4);
      h.instrument[h.head] = Math.min(1, m.instrument * 2.6);
      h.drums[h.head] = Math.min(1, m.drums * 2.2);
      h.out[h.head] = Math.min(1, Math.max(m.out_l, m.out_r) * 1.5);
      h.head = (h.head + 1) % HISTORY;
    }
    const dpr = window.devicePixelRatio || 1;
    const W = c.clientWidth;
    const H = c.clientHeight;
    if (c.width !== W * dpr || c.height !== H * dpr) {
      c.width = W * dpr;
      c.height = H * dpr;
    }
    const g = c.getContext("2d")!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, W, H);
    const lanes = getState().settings?.params.mode === "song" ? SONG_LANES : LANES;
    const left = 56;
    const laneH = (H - 16) / lanes.length;
    const n = Math.min(HISTORY, Math.floor((W - left) / 1.6));
    const step = (W - left) / n;
    const css = getComputedStyle(document.documentElement);
    const faint = css.getPropertyValue("--text-3");
    const line = css.getPropertyValue("--line");
    lanes.forEach((lane, li) => {
      const y0 = 8 + li * laneH;
      const mid = y0 + laneH / 2;
      g.strokeStyle = line;
      g.lineWidth = 1;
      g.beginPath();
      g.moveTo(left, mid);
      g.lineTo(W, mid);
      g.stroke();
      g.fillStyle = faint;
      g.font = "600 10px -apple-system, system-ui";
      g.fillText(lane.label, 18, mid + 3.5);
      const data = h[lane.key];
      const grad = g.createLinearGradient(left, 0, W, 0);
      grad.addColorStop(0, lane.colors[0] + "22");
      grad.addColorStop(0.7, lane.colors[0] + "aa");
      grad.addColorStop(1, lane.colors[1]);
      g.fillStyle = grad;
      g.beginPath();
      for (let i = 0; i <= n; i++) {
        const idx = (h.head - n + i + HISTORY * 2) % HISTORY;
        const v = data[idx] * (laneH * 0.46);
        const x = left + i * step;
        if (i === 0) g.moveTo(x, mid - v);
        else g.lineTo(x, mid - v);
      }
      for (let i = n; i >= 0; i--) {
        const idx = (h.head - n + i + HISTORY * 2) % HISTORY;
        const v = data[idx] * (laneH * 0.46);
        g.lineTo(left + i * step, mid + v);
      }
      g.closePath();
      g.fill();
    });
    // Actuator output as a thin line over everything.
    g.strokeStyle = "rgba(255,255,255,0.55)";
    g.lineWidth = 1.2;
    g.beginPath();
    for (let i = 0; i <= n; i++) {
      const idx = (h.head - n + i + HISTORY * 2) % HISTORY;
      const y = H - 6 - h.out[idx] * (H - 20);
      const x = left + i * step;
      if (i === 0) g.moveTo(x, y);
      else g.lineTo(x, y);
    }
    g.globalAlpha = 0.2;
    g.stroke();
    g.globalAlpha = 1;
  });

  return (
    <div className="visualizer">
      <canvas ref={canvas} />
    </div>
  );
}

/** Horizontal L/R bars for the actuators. */
export function LRMeter({ width = 90, height = 18 }: { width?: number; height?: number }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useFrame(() => {
    const c = canvas.current;
    if (!c) return;
    const dpr = window.devicePixelRatio || 1;
    if (c.width !== width * dpr) {
      c.width = width * dpr;
      c.height = height * dpr;
    }
    const g = c.getContext("2d")!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, width, height);
    const m = meters.smooth;
    const css = getComputedStyle(document.documentElement);
    const track = css.getPropertyValue("--track");
    [m.out_l, m.out_r].forEach((v, i) => {
      const y = i * (height / 2) + 2;
      const h = height / 2 - 4;
      g.fillStyle = track;
      g.beginPath();
      g.roundRect(0, y, width, h, h / 2);
      g.fill();
      const grad = g.createLinearGradient(0, 0, width, 0);
      grad.addColorStop(0, "#8b5cf6");
      grad.addColorStop(0.6, "#ec4899");
      grad.addColorStop(1, "#fb923c");
      g.fillStyle = grad;
      g.beginPath();
      g.roundRect(0, y, Math.max(h, Math.min(1, v * 1.6) * width), h, h / 2);
      g.fill();
    });
  });
  return <canvas ref={canvas} style={{ width, height }} />;
}
