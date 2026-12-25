// Scrolling lanes of what is being felt: sub, bass, kick, and the actuator
// output. Canvas only; reads the shared meter object every frame.
import { useRef } from "react";
import { feltMode } from "../lib/listen";
import { getState, meters } from "../lib/store";
import { useFrame } from "../lib/frames";
import { themeColour } from "../lib/theme";
import { rtl, tx, upper } from "../i18n";

type LaneKey = "sub" | "bass" | "kick" | "voice" | "instrument" | "drums";
/** Each lane is drawn in one flat colour, a CSS variable. */
const LANES: { key: LaneKey; label: string; color: string }[] = [
  { key: "sub", label: upper(tx("Sub")), color: "--c-bass" },
  { key: "bass", label: upper(tx("Bass")), color: "--c-inst" },
  { key: "kick", label: upper(tx("Kick")), color: "--c-drums" },
];
/** Song mode shows its own layers. */
const SONG_LANES: { key: LaneKey; label: string; color: string }[] = [
  { key: "voice", label: upper(tx("Voice")), color: "--c-voice" },
  { key: "instrument", label: upper(tx("Instr.")), color: "--c-inst" },
  { key: "bass", label: upper(tx("Bass")), color: "--c-bass" },
  { key: "drums", label: upper(tx("Drums")), color: "--c-drums" },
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
    const lanes = feltMode(getState()) === "song" ? SONG_LANES : LANES;
    const left = 56;
    const laneH = (H - 16) / lanes.length;
    // Over a frosted window they need shades of their own (frost.ts).
    const shade = (name: string) => (document.documentElement.dataset.window && themeColour(name.replace("--", "--frost-"))) || themeColour(name);
    const faint = shade("--text-3");
    const line = shade("--line");
    // Ticker-tape lanes: one thin vertical bar per history step, centred on
    // the lane's line, in the lane's flat colour.
    const gap = 3;
    const bars = Math.floor((W - left) / gap);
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
      g.font = rtl ? "500 11px system-ui" : "500 9.5px ui-monospace, SFMono-Regular, monospace";
      g.fillText(lane.label, 16, mid + 3.5);
      const data = h[lane.key];
      g.fillStyle = shade(lane.color) || "#ccc";
      for (let i = 0; i < bars; i++) {
        const idx = (h.head - bars + i + HISTORY * 2) % HISTORY;
        const v = Math.max(0.5, data[idx] * (laneH * 0.44));
        // Older history fades a little so the present stands out.
        g.globalAlpha = 0.35 + 0.65 * (i / bars);
        g.fillRect(left + i * gap, mid - v, 1.6, v * 2);
      }
      g.globalAlpha = 1;
    });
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
    // A narrow window has no room for it.
    if (!c?.offsetParent) return;
    const dpr = window.devicePixelRatio || 1;
    if (c.width !== width * dpr) {
      c.width = width * dpr;
      c.height = height * dpr;
    }
    const g = c.getContext("2d")!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, width, height);
    const m = meters.smooth;
    const track = themeColour("--track");
    [m.out_l, m.out_r].forEach((v, i) => {
      const y = i * (height / 2) + 2;
      const h = height / 2 - 4;
      g.fillStyle = track;
      g.beginPath();
      g.roundRect(0, y, width, h, h / 2);
      g.fill();
      g.fillStyle = themeColour("--text");
      g.beginPath();
      g.roundRect(0, y, Math.max(h, Math.min(1, v * 1.6) * width), h, h / 2);
      g.fill();
    });
  });
  return <canvas ref={canvas} style={{ width, height }} />;
}
