// Two palms drawn from dots: what each hand is feeling right now.
// Each palm fills outward from its centre with the strength of that hand's
// haptics, in the colour of the layer it carries (voice or instruments in
// the melody hand, bass in the other); drum hits flash from the centre.
// Idle, the palms are a faint dot grid, the app's touch-surface texture.
import { useRef } from "react";
import { getState, meters } from "../lib/store";
import { useFrame } from "./Controls";

type Dot = { x: number; y: number; rank: number };

/** Inside test for a palm in unit space (fingers up, thumb on the left). */
function inPalm(u: number, v: number): boolean {
  const capsule = (ax: number, ay: number, bx: number, by: number, r: number) => {
    const dx = bx - ax;
    const dy = by - ay;
    const t = Math.max(0, Math.min(1, ((u - ax) * dx + (v - ay) * dy) / (dx * dx + dy * dy)));
    const px = ax + t * dx - u;
    const py = ay + t * dy - v;
    return px * px + py * py <= r * r;
  };
  // Palm: a rounded block.
  const pr = 0.14;
  const inBlock =
    u >= 0.2 && u <= 0.82 && v >= 0.44 && v <= 0.97 &&
    !(u < 0.2 + pr && v > 0.97 - pr && (u - 0.2 - pr) ** 2 + (v - 0.97 + pr) ** 2 > pr * pr) &&
    !(u > 0.82 - pr && v > 0.97 - pr && (u - 0.82 + pr) ** 2 + (v - 0.97 + pr) ** 2 > pr * pr);
  return (
    inBlock ||
    capsule(0.3, 0.16, 0.3, 0.5, 0.062) || // index
    capsule(0.45, 0.07, 0.45, 0.5, 0.064) || // middle
    capsule(0.6, 0.12, 0.6, 0.5, 0.062) || // ring
    capsule(0.74, 0.25, 0.74, 0.52, 0.055) || // little
    capsule(0.22, 0.66, 0.05, 0.43, 0.065) // thumb
  );
}

/** Dots of one palm, ranked by distance from the palm's centre (0 = centre). */
function palmDots(x0: number, y0: number, w: number, h: number, mirror: boolean, gap: number): Dot[] {
  const dots: Dot[] = [];
  for (let y = y0; y <= y0 + h; y += gap) {
    for (let x = x0; x <= x0 + w; x += gap) {
      let u = (x - x0) / w;
      const v = (y - y0) / h;
      if (mirror) u = 1 - u;
      if (inPalm(u, v)) dots.push({ x, y, rank: 0 });
    }
  }
  const cx = x0 + w * 0.5;
  const cy = y0 + h * 0.7;
  const d = dots.map((p) => Math.hypot(p.x - cx, (p.y - cy) * 0.85));
  const order = d.map((_, i) => i).sort((a, b) => d[a] - d[b]);
  order.forEach((i, k) => (dots[i].rank = k / Math.max(1, dots.length - 1)));
  return dots;
}

export function PalmField() {
  const canvas = useRef<HTMLCanvasElement>(null);
  const layout = useRef<{ W: number; H: number; left: Dot[]; right: Dot[]; gap: number } | null>(null);

  useFrame(() => {
    const c = canvas.current;
    if (!c) return;
    const dpr = window.devicePixelRatio || 1;
    const W = c.clientWidth;
    const H = c.clientHeight;
    if (c.width !== W * dpr || c.height !== H * dpr || !layout.current) {
      c.width = W * dpr;
      c.height = H * dpr;
      const ph = Math.min(H - 140, 260);
      const pw = ph * 0.82;
      const gap = Math.max(7, Math.round(ph / 28));
      const top = 64 + (H - 140 - ph) / 2;
      const spread = Math.min(W * 0.2, 190);
      layout.current = {
        W,
        H,
        gap,
        left: palmDots(W / 2 - spread - pw, top, pw, ph, true, gap),
        right: palmDots(W / 2 + spread, top, pw, ph, false, gap),
      };
    }
    const L = layout.current!;
    const g = c.getContext("2d")!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, W, H);
    const css = getComputedStyle(document.documentElement);
    const col = (v: string) => css.getPropertyValue(v).trim();
    const off = col("--palm-off");
    const m = meters.smooth;
    const st = getState();
    const playing = st.player?.state === "playing";
    const song = st.settings?.params.mode === "song";
    const melodyRight = (st.settings?.params.song?.melody_hand ?? "right") === "right";
    const melodyColour = m.instrument > m.voice * 1.2 ? col("--c-inst") : col("--c-voice");
    const handColour = (right: boolean) => (song ? (right === melodyRight ? melodyColour : col("--c-bass")) : col("--c-bass"));
    const drum = song ? m.drums : m.kick;
    const r0 = L.gap * 0.2;
    const r1 = L.gap * 0.36;

    const draw = (dots: Dot[], level: number, colour: string) => {
      const f = playing ? Math.min(1, level * 1.7) : 0;
      // A drum hit blooms from the palm's centre, briefly.
      const burst = playing ? Math.max(0, Math.min(1, drum * (song ? 2.4 : 1.3)) - 0.15) * 0.32 : 0;
      for (const p of dots) {
        // How far inside the lit area this dot is (0 at the edge, 1 deep in).
        const lit = Math.max(0, Math.min(1, (f - p.rank) / 0.1));
        const hit = burst > 0 ? Math.max(0, Math.min(1, (burst - p.rank) / 0.06)) : 0;
        g.beginPath();
        if (hit > 0.02) {
          g.fillStyle = col("--c-drums");
          g.globalAlpha = 0.55 + 0.45 * hit;
          g.arc(p.x, p.y, r0 + (r1 - r0) * hit, 0, Math.PI * 2);
        } else if (lit > 0.02) {
          g.fillStyle = colour;
          g.globalAlpha = 0.35 + 0.65 * lit;
          g.arc(p.x, p.y, r0 + (r1 - r0) * lit, 0, Math.PI * 2);
        } else {
          g.fillStyle = off;
          g.globalAlpha = 1;
          g.arc(p.x, p.y, r0, 0, Math.PI * 2);
        }
        g.fill();
      }
      g.globalAlpha = 1;
    };
    draw(L.left, m.out_l, handColour(false));
    draw(L.right, m.out_r, handColour(true));
  });

  return <canvas ref={canvas} className="palm-field" />;
}
