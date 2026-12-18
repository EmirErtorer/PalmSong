// The song drawn without a controller, in two ways.
//
// Score: the song's real parts scrolling past a "now" line, so what is
// coming can be seen before it arrives. Sung notes sit at their pitch (high
// notes higher, long notes longer), the instruments' lead line above them,
// each drum hit as its kind (kick, snare, hi-hat), the bass as a river, and
// the beats and bars as a grid. Built on the idea of Stephen Malinowski's
// Music Animation Machine (notes as bars), with the rhythm added.
//
// Glow: the same song as a calm picture. The voice is a ribbon that rises
// and falls with the sung pitch, the bass a glow that breathes and swells on
// each beat, drum hits send rings out by kind, instruments drift as light.
//
// Both read the song's picture (notes, drums, beats) when there is one and
// the live meters otherwise, so "Any sound" still moves.
import { useEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { feltMode } from "../lib/listen";
import { getState, livePosition, meters, useStore } from "../lib/store";
import type { Picture } from "../lib/types";
import { useFrame } from "./Controls";

const calm = matchMedia("(prefers-reduced-motion: reduce)");
const KICK = 1;
const SNARE = 2;
const HAT = 4;
const BEAT = 8;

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
function rgba(hex: string, a: number) {
  const h = hex.replace("#", "");
  if (h.length !== 6) return hex;
  const n = parseInt(h, 16);
  return `rgba(${(n >> 16) & 255},${(n >> 8) & 255},${n & 255},${Math.max(0, Math.min(1, a)).toFixed(3)})`;
}

/** First index whose value (by `key`) is at least `x`, in a sorted list. */
function lowerBound<T>(list: T[], x: number, key: (v: T) => number) {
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
function noteAt(notes: Picture["voice"], t: number) {
  const i = lowerBound(notes, t, (n) => n[0]) - 1;
  for (let k = Math.max(0, i - 2); k <= i; k++) if (notes[k] && notes[k][0] <= t && t < notes[k][1]) return notes[k];
  return null;
}

/** 0..1 height of a pitch inside a range, with a little room either side. */
function pitchY(midi: number, range: [number, number]) {
  const lo = (range[0] || 55) - 3;
  const hi = Math.max(lo + 8, (range[1] || 72) + 3);
  return Math.max(0, Math.min(1, (midi - lo) / (hi - lo)));
}

/** The playing song's picture, fetched again once it's prepared. */
// One fetch per song for every view that draws it (the stage, the mini
// Score, the captions), kept for the last few songs.
const pictures = new Map<string, Promise<Picture | null>>();
function fetchPicture(id: string, ready: boolean, fresh: boolean) {
  const key = `${id}:${ready}`;
  let p = fresh ? undefined : pictures.get(key);
  if (!p) {
    p = api.picture(id).catch(() => null);
    pictures.delete(key);
    pictures.set(key, p);
    while (pictures.size > 4) pictures.delete(pictures.keys().next().value!);
  }
  return p;
}

/** What's known of the playing song, to draw it. */
export function usePicture(): Picture | null {
  const id = useStore((s) => (s.player?.listening ? null : (s.player?.track?.id ?? null)));
  const path = useStore((s) => s.player?.track?.path ?? "");
  const ready = useStore((s) => !!s.prepared[path]);
  const [pic, setPic] = useState<Picture | null>(null);
  useEffect(() => {
    setPic(null);
    if (!id) return;
    let live = true;
    let timer = 0;
    // The beat analysis may still be running when a song starts.
    const get = (tries: number, fresh: boolean) =>
      fetchPicture(id, ready, fresh).then((p) => {
        if (!live) return;
        setPic(p);
        if ((!p || !p.beats.length) && tries > 0) timer = window.setTimeout(() => get(tries - 1, true), 2000);
      });
    get(15, false);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [id, ready]);
  return pic;
}

/** Keeps a canvas sized to its box; returns its 2D context in CSS pixels. */
function fit(c: HTMLCanvasElement) {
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
type View = { g: CanvasRenderingContext2D; X: (time: number) => number; t: number; t0: number; t1: number; k: number };

/** Notes as bars at their pitch, brighter while they sound. */
function drawNotes({ g, X, t, t0, t1, k }: View, notes: Picture["voice"], range: [number, number], b: readonly [number, number], hex: string, thick: number) {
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
function drawBead({ g, X, t, k }: View, p: Picture, b: readonly [number, number]) {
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

/** The voice alone, with the lines' starts marked on it: `on` ones are set
 *  by hand. */
export function VoiceLane({ picture, marks }: { picture: Picture | null; marks: { t: number; text: string; on: boolean }[] }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  useFrame(() => {
    const c = canvas.current;
    if (!c || !c.clientWidth) return;
    const { g, W, H } = fit(c);
    const t = livePosition();
    const nowX = W * 0.32;
    const pps = (W - nowX) / AHEAD;
    const v: View = { g, X: (time) => nowX + (time - t) * pps, t, t0: t - nowX / pps, t1: t + AHEAD, k: 1 };
    const band = [30, H - 16] as const;
    if (picture?.has_notes) {
      drawNotes(v, picture.voice, picture.voice_range, band, MUSIC.voice, 8);
      drawBead(v, picture, band);
    }
    g.font = "500 11px ui-sans-serif, system-ui";
    g.textBaseline = "top";
    marks.forEach((m, i) => {
      const x = v.X(m.t);
      const room = (marks[i + 1] ? v.X(marks[i + 1].t) : W + 200) - x - 14;
      if (x > W || x + room < 0) return;
      g.fillStyle = rgba(m.on ? MUSIC.inst : MUSIC.drums, m.on ? 0.9 : 0.22);
      g.fillRect(x, 0, m.on ? 2 : 1, H);
      g.save();
      g.beginPath();
      g.rect(x, 0, Math.max(0, room), 24);
      g.clip();
      g.fillStyle = m.on ? MUSIC.inst : MUSIC.text;
      g.fillText(m.text, x + 7, 8);
      g.restore();
    });
    g.fillStyle = rgba(MUSIC.drums, 0.75);
    g.fillRect(nowX - 1, 0, 2, H);
  });
  return (
    <div className="music-scene">
      <canvas ref={canvas} />
    </div>
  );
}

// ---- Score --------------------------------------------------------------

const AHEAD = 6;

/** `mini`: the small one in the player bar, without lane names or words. */
export function ScoreScene({ picture, mini = false }: { picture: Picture | null; mini?: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const st = useRef({});

  useFrame(() => {
    const c = canvas.current;
    if (!c || !c.clientWidth) return;
    void st.current;
    const col = MUSIC;
    const { g, W, H } = fit(c);
    const p = picture;
    if (!p) return;
    const t = livePosition();
    // Lane names live in a gutter on the left; the song scrolls right of it.
    const k = mini ? 0.5 : 1;
    const gutter = mini ? 0 : 58;
    const nowX = gutter + (W - gutter) * 0.28;
    const pps = (W - nowX) / AHEAD;
    const X = (time: number) => nowX + (time - t) * pps;
    const t0 = t - (nowX - gutter) / pps;
    const t1 = t + AHEAD;

    // Bands, top to bottom.
    const top = mini ? 4 : 54;
    const bottom = H - (mini ? 4 : 16);
    const h = bottom - top;
    const band = {
      inst: [top, top + h * 0.2],
      voice: [top + h * 0.25, top + h * 0.62],
      drums: [top + h * 0.68, top + h * 0.8],
      bass: [top + h * 0.84, bottom],
    } as const;

    // Lane names first, outside the clip.
    g.font = "600 9px ui-monospace, monospace";
    g.fillStyle = col.text;
    g.textBaseline = "middle";
    const label = (name: string, b: readonly [number, number]) => !mini && g.fillText(name, 14, (b[0] + b[1]) / 2);
    if (p.has_notes) {
      label("INSTR.", band.inst);
      label("VOICE", band.voice);
    }
    label("DRUMS", band.drums);
    label("BASS", band.bass);
    g.save();
    g.beginPath();
    g.rect(gutter, 0, W - gutter, H);
    g.clip();

    // Bars and beats: the grid the rest sits on.
    for (let i = lowerBound(p.beats, t0, (x) => x); i < p.beats.length && p.beats[i] < t1; i++) {
      const x = X(p.beats[i]);
      g.fillStyle = rgba(col.drums, 0.05);
      g.fillRect(x, top, 1, h);
    }
    for (let i = lowerBound(p.downbeats, t0, (x) => x); i < p.downbeats.length && p.downbeats[i] < t1; i++) {
      const x = X(p.downbeats[i]);
      g.fillStyle = rgba(col.drums, 0.13);
      g.fillRect(x, top, 1, h);
    }

    if (p.has_notes) {
      const v = { g, X, t, t0, t1, k };
      drawNotes(v, p.instrument, p.instrument_range, band.inst, col.inst, 5);
      drawNotes(v, p.voice, p.voice_range, band.voice, col.voice, 8);
      drawBead(v, p, band.voice);
    } else if (!mini) {
      g.fillStyle = col.text;
      g.font = "13px var(--font), system-ui";
      g.textAlign = "center";
      g.fillText("Prepare this song to see its melody here", (nowX + W) / 2, (band.inst[0] + band.voice[1]) / 2);
      g.textAlign = "start";
      g.font = "600 9px ui-monospace, monospace";
    }

    // Drums: kick low and round, snare a bar, hi-hat a small dot up top.
    const dTop = band.drums[0];
    const dH = band.drums[1] - band.drums[0];
    for (let i = lowerBound(p.drums, t0, (d) => d[0]); i < p.drums.length && p.drums[i][0] < t1; i++) {
      const [time, kinds] = p.drums[i];
      const x = X(time);
      const age = t - time;
      const hit = age >= 0 && age < 0.25 ? 1 - age / 0.25 : 0;
      const a = age > 0 ? 0.3 + hit * 0.7 : 0.75;
      if (kinds & KICK) {
        const r = k * ((kinds & BEAT ? 6 : 5) + hit * 5);
        g.fillStyle = rgba(col.drums, a);
        g.beginPath();
        g.arc(x, dTop + dH * 0.75, r, 0, Math.PI * 2);
        g.fill();
      }
      if (kinds & SNARE) {
        g.fillStyle = rgba(col.drums, a);
        g.fillRect(x - k * (1.5 + hit), dTop + dH * 0.15, k * (3 + hit * 2), dH * 0.55);
      }
      if (kinds & HAT && !(kinds & (KICK | SNARE))) {
        g.fillStyle = rgba(col.drums, a * 0.7);
        g.beginPath();
        g.arc(x, dTop + dH * 0.1, k * (1.8 + hit * 1.5), 0, Math.PI * 2);
        g.fill();
      }
    }

    // Bass: a river whose width is how much bass is playing.
    if (p.bass.length) {
      const mid = (band.bass[0] + band.bass[1]) / 2;
      const half = (band.bass[1] - band.bass[0]) / 2;
      const step = 4;
      const at = (x: number) => {
        const time = t + (x - nowX) / pps;
        const v = p.bass[Math.floor(time * 20)] ?? 0;
        return (v / 255) * half;
      };
      g.beginPath();
      for (let x = gutter; x <= W; x += step) g.lineTo(x, mid - at(x));
      for (let x = W; x >= gutter; x -= step) g.lineTo(x, mid + at(x));
      g.closePath();
      const grad = g.createLinearGradient(gutter, 0, W, 0);
      grad.addColorStop(0, rgba(col.bass, 0.25));
      grad.addColorStop((nowX - gutter) / (W - gutter), rgba(col.bass, 0.95));
      grad.addColorStop(1, rgba(col.bass, 0.5));
      g.fillStyle = grad;
      g.fill();
    }

    g.restore();
    // Now.
    g.fillStyle = rgba(col.drums, 0.55);
    g.fillRect(nowX - 0.5, top - (mini ? 0 : 6), 1, h + (mini ? 0 : 6));
  });

  return (
    <div className="music-scene">
      <canvas ref={canvas} />
      {!picture && !mini && <div className="music-scene-msg muted">Play a song from your library to see its parts.</div>}
    </div>
  );
}

// ---- Glow ---------------------------------------------------------------

const TRAIL = 180; // samples at 60 a second: three seconds each way
const MOTES = 70;

type Mote = { x: number; y: number; vx: number; vy: number; r: number; life: number };
type Burst = { kind: "kick" | "snare" | "hat"; age: number; strength: number; x: number; y: number; sparks: { a: number; v: number }[] };

/** Everything starts from one point in the middle: the voice leaves it as a
 * ribbon spreading to both sides at the height of the sung pitch, drum hits
 * burst out of it, the bass glows behind it and instruments drift around. */
export function GlowScene({ picture }: { picture: Picture | null }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const st = useRef({
    level: new Float32Array(TRAIL),
    pitch: new Float32Array(TRAIL).fill(0.5),
    head: 0,
    acc: 0,
    motes: [] as Mote[],
    bursts: [] as Burst[],
    lastDrum: 0,
    lastT: -1,
    pulse: 0,
    pitchNow: 0.5,
    bass: 0,
    t: 0,
  });

  useFrame((dt) => {
    const c = canvas.current;
    if (!c || !c.clientWidth) return;
    const s = st.current;
    const col = MUSIC;
    const m = meters.smooth;
    const raw = meters.raw;
    const song = feltMode(getState()) === "song";
    const quiet = calm.matches;
    const p = picture;
    const t = livePosition();
    if (s.lastT < 0 || t < s.lastT || t - s.lastT > 0.5) s.lastT = t;

    const voice = song ? Math.min(1, m.voice * 2.4) : 0;
    const inst = song ? Math.min(1, m.instrument * 2.6) : Math.min(1, Math.max(m.music_l, m.music_r) * 0.8);
    const bass = Math.min(1, song ? m.bass * 1.6 : Math.max(m.sub * 1.4, m.bass * 1.6));
    s.t += dt;
    s.bass += (bass - s.bass) * (1 - Math.exp(-dt / 0.1));

    // The sung pitch glides between notes, as a voice does.
    const n = p?.has_notes ? noteAt(p.voice, t) : null;
    if (n) s.pitchNow += (pitchY(n[2], p!.voice_range) - s.pitchNow) * (1 - Math.exp(-dt / 0.12));

    const { g, W, H } = fit(c);
    const cx = W / 2;
    const mid = H / 2;
    const unit = Math.min(W, H);
    const yOf = (pitch: number) => mid + (0.5 - pitch) * H * 0.5;
    const headY = yOf(s.pitchNow);

    // Drum hits, from the song's own drum part when it's known.
    const burst = (kinds: number, strength: number) => {
      if (s.bursts.length > 16) return;
      const kind = kinds & KICK ? "kick" : kinds & SNARE ? "snare" : kinds & HAT ? "hat" : null;
      if (!kind) return;
      const sparks =
        kind === "snare"
          ? Array.from({ length: quiet ? 4 : 9 }, () => ({ a: Math.random() * Math.PI * 2, v: 0.6 + Math.random() * 0.6 }))
          : kind === "hat"
            ? Array.from({ length: 2 }, () => ({ a: Math.random() * Math.PI * 2, v: 0.15 + Math.random() * 0.2 }))
            : [];
      s.bursts.push({ kind, age: 0, strength, x: cx, y: headY, sparks });
    };
    if (p && p.beats.length) {
      for (let i = lowerBound(p.beats, s.lastT, (x) => x); i < p.beats.length && p.beats[i] <= t; i++) {
        if (p.beats[i] <= s.lastT) continue;
        const bar = lowerBound(p.downbeats, p.beats[i] - 0.02, (x) => x);
        s.pulse = Math.max(s.pulse, Math.abs((p.downbeats[bar] ?? -1) - p.beats[i]) < 0.04 ? 1 : 0.5);
      }
      for (let i = lowerBound(p.drums, s.lastT, (d) => d[0]); i < p.drums.length && p.drums[i][0] <= t; i++) {
        if (p.drums[i][0] > s.lastT) burst(p.drums[i][1], quiet ? 0.5 : 1);
      }
    } else {
      const drum = Math.min(1, song ? raw.drums * 2.2 : raw.kick);
      if (drum > 0.35 && drum > s.lastDrum + 0.15) burst(KICK, drum * (quiet ? 0.5 : 1));
      s.lastDrum = drum;
    }
    s.lastT = t;
    s.pulse *= Math.exp(-dt / 0.2);

    s.acc += dt * 60;
    while (s.acc >= 1) {
      s.acc -= 1;
      s.head = (s.head + 1) % TRAIL;
      s.level[s.head] = voice;
      s.pitch[s.head] = s.pitchNow;
    }

    // Bass: a violet glow behind everything, breathing, swelling on beats.
    const br = unit * (0.35 + s.bass * 0.4 + s.pulse * (quiet ? 0.02 : 0.08));
    const bg = g.createRadialGradient(cx, mid, 0, cx, mid, br);
    bg.addColorStop(0, rgba(col.bass, 0.12 + s.bass * 0.45 + s.pulse * 0.1));
    bg.addColorStop(0.5, rgba(col.bass, 0.05 + s.bass * 0.16));
    bg.addColorStop(1, rgba(col.bass, 0));
    g.fillStyle = bg;
    g.fillRect(0, 0, W, H);

    g.globalCompositeOperation = "lighter";

    // Instruments: amber light drifting up, more and brighter as they play.
    const want = Math.round(MOTES * (quiet ? 0.4 : 1) * (0.2 + inst * 0.8));
    while (s.motes.length < want) {
      s.motes.push({ x: (Math.random() - 0.5) * 1.7, y: -0.1 + Math.random() * 0.45, vx: (Math.random() - 0.5) * 0.02, vy: -0.02 - Math.random() * 0.04, r: 0.8 + Math.random() * 1.6, life: 0 });
    }
    const speed = quiet ? 0.4 : 1;
    s.motes = s.motes.filter((q, i) => {
      q.life += dt;
      q.x += q.vx * dt * speed;
      q.y += q.vy * dt * speed * (0.5 + inst);
      if (q.y < -0.45 || (i >= want && Math.random() < dt * 2)) return false;
      const a = Math.min(1, q.life / 1) * Math.min(1, (q.y + 0.45) * 4) * (0.15 + inst * 0.65);
      g.fillStyle = rgba(col.inst, a);
      g.beginPath();
      g.arc(cx + q.x * W * 0.5, mid + q.y * H, q.r * (1 + inst * 0.8), 0, Math.PI * 2);
      g.fill();
      return true;
    });

    // Voice: one ribbon leaving the middle to both sides. Its height is the
    // pitch, its thickness how loud the singing is; older singing fades out.
    const step = 3;
    const pts: { d: number; y: number; w: number; a: number }[] = [];
    for (let k = 0; k < TRAIL; k += step) {
      const i = (s.head - k + TRAIL) % TRAIL;
      const v = s.level[i];
      const age = k / TRAIL;
      pts.push({ d: age * W * 0.47, y: yOf(s.pitch[i]), w: 0.8 + v * 16 * (1 - age * 0.5), a: v });
    }
    // Drawn as one filled band per side: the top edge out, the bottom
    // edge back, through midpoints so the curve stays smooth.
    g.globalCompositeOperation = "source-over";
    const edge = (side: number, sign: number, list: typeof pts) => {
      for (let k = 0; k < list.length - 1; k++) {
        const a = list[k];
        const b = list[k + 1];
        const ax = cx + side * a.d;
        const ay = a.y + (sign * a.w) / 2;
        const mx = (ax + cx + side * b.d) / 2;
        const my = (ay + b.y + (sign * b.w) / 2) / 2;
        if (k === 0) g.lineTo(ax, ay);
        g.quadraticCurveTo(ax, ay, mx, my);
      }
    };
    for (const side of [-1, 1]) {
      g.beginPath();
      g.moveTo(cx, pts[0].y);
      edge(side, -1, pts);
      edge(side, 1, [...pts].reverse());
      g.closePath();
      const fade = g.createLinearGradient(cx, 0, cx + side * W * 0.47, 0);
      fade.addColorStop(0, rgba(col.voice, 0.95));
      fade.addColorStop(0.5, rgba(col.voice, 0.5));
      fade.addColorStop(1, rgba(col.voice, 0));
      g.fillStyle = fade;
      g.shadowColor = rgba(col.voice, 0.7);
      g.shadowBlur = 8 + voice * 10;
      g.fill();
    }
    g.shadowBlur = 0;
    g.globalCompositeOperation = "lighter";
    // The point it all comes from.
    g.fillStyle = rgba(col.voice, 0.35 + voice * 0.65);
    g.shadowColor = col.voice;
    g.shadowBlur = 10 + voice * 20;
    g.beginPath();
    g.arc(cx, headY, 3 + voice * 6, 0, Math.PI * 2);
    g.fill();
    g.shadowBlur = 0;

    // Drums: a soft flash for kicks, sparks for snares, a twinkle for hats.
    s.bursts = s.bursts.filter((b) => {
      b.age += dt * (quiet ? 0.6 : 1);
      const life = b.kind === "kick" ? 0.45 : b.kind === "snare" ? 0.35 : 0.25;
      const f = b.age / life;
      if (f >= 1) return false;
      if (b.kind === "kick") {
        const r = unit * (0.06 + f * 0.22);
        const kg = g.createRadialGradient(b.x, b.y, 0, b.x, b.y, r);
        kg.addColorStop(0, rgba(col.drums, 0.45 * b.strength * (1 - f)));
        kg.addColorStop(0.7, rgba(col.drums, 0.16 * b.strength * (1 - f)));
        kg.addColorStop(1, rgba(col.drums, 0));
        g.fillStyle = kg;
        g.beginPath();
        g.arc(b.x, b.y, r, 0, Math.PI * 2);
        g.fill();
      } else {
        g.fillStyle = rgba(col.drums, (b.kind === "snare" ? 0.9 : 0.6) * b.strength * (1 - f));
        for (const sp of b.sparks) {
          const d = unit * sp.v * (b.kind === "snare" ? 0.22 : 0.12) * f;
          g.beginPath();
          g.arc(b.x + Math.cos(sp.a) * d, b.y + Math.sin(sp.a) * d * 0.7, b.kind === "snare" ? 1.8 : 1.2, 0, Math.PI * 2);
          g.fill();
        }
      }
      return true;
    });
    g.globalCompositeOperation = "source-over";
  });

  return (
    <div className="music-scene">
      <canvas ref={canvas} />
    </div>
  );
}

/** What each part of the Glow picture is, in its colours. */
export function MusicLegend({ song }: { song: boolean }) {
  const parts = song
    ? [
        [MUSIC.voice, "Voice", "the ribbon: higher when the singing goes up, thicker when it's loud"],
        [MUSIC.inst, "Instruments", "the drifting light"],
        [MUSIC.bass, "Bass", "the glow: it swells on each beat"],
        [MUSIC.drums, "Drums", "bursts from the middle: a soft flash for kicks, sparks for snares, a twinkle for hi-hats"],
      ]
    : [
        [MUSIC.inst, "Music", "the drifting light"],
        [MUSIC.bass, "Bass", "the glow: it swells on each beat"],
        [MUSIC.drums, "Drums", "bursts from the middle: a soft flash for kicks, sparks for snares, a twinkle for hi-hats"],
      ];
  return (
    <div className="music-legend">
      {parts.map(([c, name, what]) => (
        <span key={name} title={`${name}: ${what}`}>
          <i style={{ background: c }} />
          {name}
        </span>
      ))}
    </div>
  );
}
