// What the music views share: a canvas that fits its box, and
// notes drawn at their pitch.
import { MUSIC } from "../../lib/colours";
import type { Picture } from "../../lib/types";

/** How far ahead Score and the voice lane show (s). */
export const AHEAD = 6;

/** The kinds of drum hit in `Picture.drums`; BEAT: on the beat. */
export const KICK = 1;
export const SNARE = 2;
export const HAT = 4;
export const BEAT = 8;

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

/** Values a second in `Picture.bass`. */
const BASS_RATE = 20;

/** The bass as 0..1 with round shoulders: loud bass is at its highest for whole stretches. */
export function smoothed(bass: number[]) {
  const weights = [0.06, 0.12, 0.2, 0.24, 0.2, 0.12, 0.06];
  return bass.map((_, i) => weights.reduce((sum, w, j) => sum + (w * (bass[i + j - 3] ?? 0)) / 255, 0));
}

/** The bass as a river, as wide as it's loud and a thread when it's silent. Its points sit at fixed
 *  times of the song, so it scrolls without changing shape. */
export function drawBass({ g, X, t, t0, t1, k }: View, bass: number[], b: readonly [number, number], hex: string) {
  const first = Math.max(0, Math.floor(t0 * BASS_RATE) - 1);
  const last = Math.min(bass.length - 1, Math.ceil(t1 * BASS_RATE) + 1);
  if (last <= first) return;
  const mid = (b[0] + b[1]) / 2;
  const half = (b[1] - b[0]) / 2;
  const x = (i: number) => X((i + 0.5) / BASS_RATE);
  const river = (width: number) => {
    const y = (i: number, side: number) => mid + side * Math.max(0.6 * k, bass[i] * half * width);
    g.beginPath();
    g.moveTo(x(first), y(first, -1));
    for (let i = first; i < last; i++) g.quadraticCurveTo(x(i), y(i, -1), (x(i) + x(i + 1)) / 2, (y(i, -1) + y(i + 1, -1)) / 2);
    g.lineTo(x(last), y(last, -1));
    g.lineTo(x(last), y(last, 1));
    for (let i = last; i > first; i--) g.quadraticCurveTo(x(i), y(i, 1), (x(i) + x(i - 1)) / 2, (y(i, 1) + y(i - 1, 1)) / 2);
    g.lineTo(x(first), y(first, 1));
    g.closePath();
  };
  const now = X(t);
  const from = X(t0);
  const to = X(t1);
  // Dim once played, brightest at the now line, then fading into the distance.
  const shade = (color: string, most: number) => {
    const at = (now - from) / (to - from);
    const grad = g.createLinearGradient(from, 0, to, 0);
    grad.addColorStop(0, rgba(color, 0.12 * most));
    grad.addColorStop(Math.max(0, at - 0.03), rgba(color, 0.34 * most));
    grad.addColorStop(at, rgba(color, most));
    grad.addColorStop(Math.min(1, at + 0.12), rgba(color, 0.72 * most));
    grad.addColorStop(1, rgba(color, 0.4 * most));
    return grad;
  };
  river(1);
  g.fillStyle = shade(hex, 1);
  g.fill();
  river(0.42);
  g.fillStyle = shade(MUSIC.drums, 0.26);
  g.fill();

  // A glow where it's playing.
  const i = Math.max(0, Math.min(last - 1, t * BASS_RATE - 0.5));
  const n = Math.floor(i);
  const loud = bass[n] + (bass[n + 1] - bass[n]) * (i - n);
  if (loud > 0.05) {
    const r = half * (0.8 + loud * 1.2);
    const glow = g.createRadialGradient(now, mid, 0, now, mid, r);
    glow.addColorStop(0, rgba(hex, 0.6 * loud));
    glow.addColorStop(1, rgba(hex, 0));
    g.fillStyle = glow;
    g.fillRect(now - r, mid - r, r * 2, r * 2);
  }
}
