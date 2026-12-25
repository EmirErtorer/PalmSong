// What the music views share: a canvas that fits its box, and
// notes drawn at their pitch.
import { MUSIC } from "../../lib/colours";
import type { Picture } from "../../lib/types";
import { tx } from "../../i18n";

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

/** How bright something at `x` is: dim once played, brightest at the now line, softer ahead. */
function shade({ g, X, t, t0, t1 }: View, hex: string, most = 1) {
  const [from, now, to] = [X(t0), X(t), X(t1)];
  const at = (now - from) / (to - from);
  const grad = g.createLinearGradient(from, 0, to, 0);
  grad.addColorStop(0, rgba(hex, 0.2 * most));
  grad.addColorStop(at, rgba(hex, 0.38 * most));
  grad.addColorStop(at, rgba(hex, most));
  grad.addColorStop(Math.min(1, at + 0.1), rgba(hex, 0.85 * most));
  grad.addColorStop(1, rgba(hex, 0.6 * most));
  return grad;
}

type Band = readonly [number, number];
const yOf = (midi: number, range: [number, number], b: Band) => b[1] - pitchY(midi, range) * (b[1] - b[0]);

/** Played notes: even bars at their pitch, struck at the front and ringing on. */
export function drawNotes({ g, X, t, t0, t1, k }: View, notes: Picture["instrument"], range: [number, number], b: Band, hex: string) {
  const th = 5 * k;
  for (let i = lowerBound(notes, t0 - 8, (n) => n[0]); i < notes.length && notes[i][0] < t1; i++) {
    const [a, e, midi] = notes[i];
    if (e < t0) continue;
    const x0 = X(a);
    const x1 = Math.max(x0 + th, X(e) - 2 * k);
    const y = yOf(midi, range, b);
    const on = a <= t && t < e;
    const most = on ? 1 : e <= t ? 0.35 : 0.85;
    const ring = g.createLinearGradient(x0, 0, x0 + Math.max(24 * k, x1 - x0), 0);
    ring.addColorStop(0, rgba(hex, most));
    ring.addColorStop(1, rgba(hex, most * (on ? 0.7 : 0.4)));
    g.fillStyle = ring;
    g.beginPath();
    g.roundRect(x0, y - th / 2, x1 - x0, th, th / 2);
    g.fill();
  }
}

/** The singing as one line that glides from note to note, and lifts off for a breath or a leap. A
 *  bead rides on it at the now line. */
export function drawVoice(v: View, notes: Picture["voice"], range: [number, number], b: Band, hex: string) {
  const { g, X, t, t0, t1, k } = v;
  const th = 5 * k;
  const now = X(t);
  let bead: number | null = null;
  const joined = (i: number) => !!notes[i + 1] && notes[i + 1][0] - notes[i][1] < 0.14 && Math.abs(notes[i + 1][2] - notes[i][2]) <= 7;
  let i = Math.max(0, lowerBound(notes, t0 - 8, (n) => n[0]) - 1);
  while (i > 0 && joined(i - 1)) i--;
  g.beginPath();
  for (; i < notes.length && notes[i][0] < t1; i++) {
    const [a, e, midi] = notes[i];
    const y = yOf(midi, range, b);
    const half = (X(e) - X(a)) / 2;
    if (a <= t && t < e) bead = y;
    if (!i || !joined(i - 1)) g.moveTo(X(a) + Math.min(half, th / 2), y);
    if (!joined(i)) {
      g.lineTo(X(e) - Math.min(half - 0.1, th / 2), y);
      continue;
    }
    const [a2, e2, midi2] = notes[i + 1];
    const from = X(e) - Math.min(half, 6 * k);
    const to = X(a2) + Math.min((X(e2) - X(a2)) / 2, 6 * k);
    const mid = (from + to) / 2;
    const y2 = yOf(midi2, range, b);
    g.lineTo(from, y);
    g.bezierCurveTo(mid, y, mid, y2, to, y2);
    if (from <= now && now < to) {
      // How far along the curve the now line crosses it.
      let [lo, hi] = [0, 1];
      for (let k = 0; k < 12; k++) {
        const u = (lo + hi) / 2;
        const x = from * (1 - u) ** 3 + 3 * mid * u * (1 - u) + to * u ** 3;
        if (x < now) lo = u;
        else hi = u;
      }
      bead = y + (y2 - y) * lo * lo * (3 - 2 * lo);
    }
  }
  g.lineCap = "round";
  g.lineJoin = "round";
  // A halo around what's being sung.
  if (bead != null) {
    const halo = g.createRadialGradient(now, bead, 0, now, bead, 26 * k);
    halo.addColorStop(0, rgba(hex, 0.4));
    halo.addColorStop(1, rgba(hex, 0));
    g.strokeStyle = halo;
    g.lineWidth = th * 2.2;
    g.stroke();
  }
  g.strokeStyle = shade(v, hex);
  g.lineWidth = th;
  g.stroke();
  if (bead == null) return;
  g.fillStyle = MUSIC.drums;
  g.beginPath();
  g.arc(now, bead, 4.5 * k, 0, Math.PI * 2);
  g.fill();
}

/** The drums, a row each. Every hit has the same shape: a stroke as tall as it's strong, and its
 *  sound dying away behind it. */
export const DRUM_ROWS = [
  { kind: HAT, name: tx("Hi-hat"), ring: 7, wide: 2 },
  { kind: SNARE, name: tx("Snare"), ring: 15, wide: 3 },
  { kind: KICK, name: tx("Kick"), ring: 26, wide: 4 },
];
export function drawDrums({ g, X, t, t0, t1, k }: View, drums: Picture["drums"], b: Band, hex: string) {
  const row = (b[1] - b[0]) / DRUM_ROWS.length;
  DRUM_ROWS.forEach(({ kind, ring, wide }, r) => {
    const mid = b[0] + row * (r + 0.5);
    g.fillStyle = rgba(hex, 0.07);
    g.fillRect(X(t0), mid - 0.5, X(t1) - X(t0), 1);
    for (let i = lowerBound(drums, t0 - 0.5, (d) => d[0]); i < drums.length && drums[i][0] < t1; i++) {
      const [time, kinds, strength] = drums[i];
      if (!(kinds & kind)) continue;
      const age = t - time;
      const hit = age >= 0 && age < 0.22 ? 1 - age / 0.22 : 0;
      const most = age < 0 ? 0.85 : 0.3 + 0.7 * hit;
      const half = (row * 0.42 * (0.5 + 0.5 * Math.min(1, strength))) * (1 + 0.25 * hit);
      const x = X(time);
      g.fillStyle = rgba(hex, most * 0.28);
      g.beginPath();
      g.moveTo(x, mid - half);
      g.quadraticCurveTo(x + ring * k * 0.25, mid - half * 0.2, x + ring * k, mid);
      g.quadraticCurveTo(x + ring * k * 0.25, mid + half * 0.2, x, mid + half);
      g.fill();
      g.fillStyle = rgba(hex, most);
      g.beginPath();
      g.roundRect(x, mid - half, wide * k, half * 2, (wide * k) / 2);
      g.fill();
    }
  });
}

/** Values a second in `Picture.bass`. */
const BASS_RATE = 50;

/** The bass as strokes, as tall as it's loud. Each keeps its moment of the song, so they scroll
 *  without changing. */
export function drawBass(v: View, bass: number[], b: Band, hex: string) {
  const { g, X, t0, t1, k } = v;
  const mid = (b[0] + b[1]) / 2;
  const pitch = (X(1) - X(0)) / BASS_RATE;
  const every = Math.max(1, Math.ceil(3.2 / pitch));
  const wide = pitch * every * 0.6;
  g.beginPath();
  for (let i = Math.max(0, Math.floor((t0 * BASS_RATE) / every) * every); i < Math.min(bass.length, t1 * BASS_RATE); i += every) {
    let level = 0;
    for (let j = i; j < i + every; j++) level = Math.max(level, bass[j] ?? 0);
    const half = Math.max(0.5 * k, (level / 255) * ((b[1] - b[0]) / 2));
    g.roundRect(X(i / BASS_RATE), mid - half, wide, half * 2, wide / 2);
  }
  g.fillStyle = shade(v, hex);
  g.fill();
}

const NAMES = ["C", "C♯", "D", "D♯", "E", "F", "F♯", "G", "G♯", "A", "A♯", "B"];
/** "A4" for 69. */
export const noteName = (midi: number) => NAMES[((Math.round(midi) % 12) + 12) % 12] + (Math.floor(Math.round(midi) / 12) - 1);
export { yOf };
