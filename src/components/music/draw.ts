// What the music views share: their colours, a canvas that fits its box, and
// notes drawn at their pitch.
import type { Picture } from "../../lib/types";

/** How far ahead Score and the voice lane show (s). */
export const AHEAD = 6;

/** The kinds of drum hit in `Picture.drums`; BEAT: on the beat. */
export const KICK = 1;
export const SNARE = 2;
export const HAT = 4;
export const BEAT = 8;

/** The music views' own colours: four hues that can't be mixed up, on
 * their own dark backdrop (so they read the same in the light theme). */
export const MUSIC = {
  voice: "#ff4f8b",
  inst: "#ffb547",
  bass: "#7a63ff",
  drums: "#f4f1ec",
  text: "#9a8f92",
};

/** "#rrggbb" plus an alpha, as rgba(). */
export function rgba(hex: string, a: number) {
  const h = hex.replace("#", "");
  if (h.length !== 6) return hex;
  const n = parseInt(h, 16);
  return `rgba(${(n >> 16) & 255},${(n >> 8) & 255},${n & 255},${Math.max(0, Math.min(1, a)).toFixed(3)})`;
}

/** First index whose value (by `key`) is at least `x`, in a sorted list. */
export function lowerBound<T>(list: T[], x: number, key: (v: T) => number) {
  let lo = 0;
  let hi = list.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (key(list[mid]) < x) lo = mid + 1;
    else hi = mid;
  }
  return lo;
}

/** The note sounding at `t`, if any. */
export function noteAt(notes: Picture["voice"], t: number) {
  const i = lowerBound(notes, t, (n) => n[0]) - 1;
  for (let k = Math.max(0, i - 2); k <= i; k++) if (notes[k] && notes[k][0] <= t && t < notes[k][1]) return notes[k];
  return null;
}

/** 0..1 height of a pitch inside a range, with a little room either side. */
export function pitchY(midi: number, range: [number, number]) {
  const lo = (range[0] || 55) - 3;
  const hi = Math.max(lo + 8, (range[1] || 72) + 3);
  return Math.max(0, Math.min(1, (midi - lo) / (hi - lo)));
}

/** Keeps a canvas sized to its box; returns its 2D context in CSS pixels. */
export function fit(c: HTMLCanvasElement) {
  const dpr = window.devicePixelRatio || 1;
  const W = c.clientWidth;
  const H = c.clientHeight;
  if (c.width !== Math.round(W * dpr) || c.height !== Math.round(H * dpr)) {
    c.width = Math.round(W * dpr);
    c.height = Math.round(H * dpr);
  }
  const g = c.getContext("2d")!;
  g.setTransform(dpr, 0, 0, dpr, 0, 0);
  g.clearRect(0, 0, W, H);
  return { g, W, H };
}

/** A drawing with time running left to right: `X` places a time, `t` is now,
 *  `t0`..`t1` are in sight, `k` scales the marks. */
export type View = { g: CanvasRenderingContext2D; X: (time: number) => number; t: number; t0: number; t1: number; k: number };

/** Notes as bars at their pitch, brighter while they sound. */
export function drawNotes({ g, X, t, t0, t1, k }: View, notes: Picture["voice"], range: [number, number], b: readonly [number, number], hex: string, thick: number) {
  for (let i = lowerBound(notes, t0 - 4, (n) => n[0]); i < notes.length && notes[i][0] < t1; i++) {
    const [a, e, midi, level] = notes[i];
    if (e < t0) continue;
    const x0 = X(a);
    const x1 = Math.max(x0 + 3, X(e) - 1);
    const y = b[1] - pitchY(midi, range) * (b[1] - b[0]);
    const on = a <= t && t < e;
    const past = e <= t;
    const alpha = on ? 1 : past ? 0.28 : 0.45 + level * 0.4;
    const th = k * thick * (0.7 + level * 0.6) * (on ? 1.35 : 1);
    g.fillStyle = rgba(hex, alpha);
    if (on) {
      g.shadowColor = rgba(hex, 0.9);
      g.shadowBlur = 12 * k;
    }
    g.beginPath();
    g.roundRect(x0, y - th / 2, x1 - x0, th, th / 2);
    g.fill();
    g.shadowBlur = 0;
  }
}

/** A bead on the now line at the pitch being sung. */
export function drawBead({ g, X, t, k }: View, p: Picture, b: readonly [number, number]) {
  const n = noteAt(p.voice, t);
  if (!n) return;
  g.fillStyle = MUSIC.drums;
  g.shadowColor = rgba(MUSIC.voice, 1);
  g.shadowBlur = 16 * k;
  g.beginPath();
  g.arc(X(t), b[1] - pitchY(n[2], p.voice_range) * (b[1] - b[0]), 5 * k, 0, Math.PI * 2);
  g.fill();
  g.shadowBlur = 0;
}
