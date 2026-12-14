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

type Colours = { voice: string; inst: string; bass: string; drums: string; line: string; text: string };

function readColours(el: Element): Colours {
  const cs = getComputedStyle(el);
  const v = (n: string, f: string) => cs.getPropertyValue(n).trim() || f;
  return {
    voice: v("--c-voice", "#ff3d7f"),
    inst: v("--c-inst", "#ffb4c8"),
    bass: v("--c-bass", "#d3162f"),
    drums: v("--c-drums", "#f4ecea"),
    line: v("--line", "#2a2224"),
    text: v("--text-3", "#8a7d80"),
  };
}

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
    const get = (tries: number) =>
      api
        .picture(id)
        .then((p) => {
          if (!live) return;
          setPic(p);
          if ((!p || !p.beats.length) && tries > 0) timer = window.setTimeout(() => get(tries - 1), 2000);
        })
        .catch(() => {});
    get(15);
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

// ---- Score --------------------------------------------------------------

const AHEAD = 6;

export function ScoreScene({ picture }: { picture: Picture | null }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const st = useRef({ colours: null as Colours | null, at: 0, flash: new Map<number, number>() });

  useFrame((_dt, now) => {
    const c = canvas.current;
    if (!c || !c.clientWidth) return;
    const s = st.current;
    if (!s.colours || now - s.at > 2000) {
      s.colours = readColours(c);
      s.at = now;
    }
    const col = s.colours;
    const { g, W, H } = fit(c);
    const p = picture;
    if (!p) return;
    const t = livePosition();
    // Lane names live in a gutter on the left; the song scrolls right of it.
    const gutter = 58;
    const nowX = gutter + (W - gutter) * 0.28;
    const pps = (W - nowX) / AHEAD;
    const X = (time: number) => nowX + (time - t) * pps;
    const t0 = t - (nowX - gutter) / pps;
    const t1 = t + AHEAD;

    // Bands, top to bottom.
    const top = 54;
    const bottom = H - 16;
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
    const label = (name: string, b: readonly [number, number]) => g.fillText(name, 14, (b[0] + b[1]) / 2);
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

    // Notes: bars at their pitch, brighter while they sound.
    const drawNotes = (notes: Picture["voice"], range: [number, number], b: readonly [number, number], hex: string, thick: number) => {
      const from = lowerBound(notes, t0 - 4, (n) => n[0]);
      for (let i = from; i < notes.length && notes[i][0] < t1; i++) {
        const [a, e, midi, level] = notes[i];
        if (e < t0) continue;
        const x0 = X(a);
        const x1 = Math.max(x0 + 3, X(e) - 1);
        const y = b[1] - pitchY(midi, range) * (b[1] - b[0]);
        const on = a <= t && t < e;
        const past = e <= t;
        const alpha = on ? 1 : past ? 0.28 : 0.45 + level * 0.4;
        const th = thick * (0.7 + level * 0.6) * (on ? 1.35 : 1);
        g.fillStyle = rgba(hex, alpha);
        if (on) {
          g.shadowColor = rgba(hex, 0.9);
          g.shadowBlur = 12;
        }
        g.beginPath();
        g.roundRect(x0, y - th / 2, x1 - x0, th, th / 2);
        g.fill();
        g.shadowBlur = 0;
      }
    };
    if (p.has_notes) {
      drawNotes(p.instrument, p.instrument_range, band.inst, col.inst, 5);
      drawNotes(p.voice, p.voice_range, band.voice, col.voice, 8);
      // A bead on the now line at the pitch being sung.
      const n = noteAt(p.voice, t);
      if (n) {
        const y = band.voice[1] - pitchY(n[2], p.voice_range) * (band.voice[1] - band.voice[0]);
        g.fillStyle = col.drums;
        g.shadowColor = rgba(col.voice, 1);
        g.shadowBlur = 16;
        g.beginPath();
        g.arc(nowX, y, 5, 0, Math.PI * 2);
        g.fill();
        g.shadowBlur = 0;
      }
    } else {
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
        const r = (kinds & BEAT ? 6 : 5) + hit * 5;
        g.fillStyle = rgba(col.drums, a);
        g.beginPath();
        g.arc(x, dTop + dH * 0.75, r, 0, Math.PI * 2);
        g.fill();
      }
      if (kinds & SNARE) {
        g.fillStyle = rgba(col.drums, a);
        g.fillRect(x - 1.5 - hit, dTop + dH * 0.15, 3 + hit * 2, dH * 0.55);
      }
      if (kinds & HAT && !(kinds & (KICK | SNARE))) {
        g.fillStyle = rgba(col.drums, a * 0.7);
        g.beginPath();
        g.arc(x, dTop + dH * 0.1, 1.8 + hit * 1.5, 0, Math.PI * 2);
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
    g.fillRect(nowX - 0.5, top - 6, 1, h + 6);
  });

  return (
    <div className="music-scene">
      <canvas ref={canvas} />
      {!picture && <div className="music-scene-msg muted">Play a song from your library to see its parts.</div>}
    </div>
  );
}

// ---- Glow ---------------------------------------------------------------

const RIBBON = 240;
const MOTES = 90;

type Mote = { x: number; y: number; vx: number; vy: number; r: number; life: number };
type Ring = { r: number; a: number; w: number; speed: number; squash: number };

export function GlowScene({ picture }: { picture: Picture | null }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const st = useRef({
    level: new Float32Array(RIBBON),
    pitch: new Float32Array(RIBBON).fill(0.5),
    head: 0,
    acc: 0,
    motes: [] as Mote[],
    rings: [] as Ring[],
    lastDrum: 0,
    lastT: -1,
    pulse: 0,
    pitchNow: 0.5,
    lean: 0,
    bass: 0,
    t: 0,
    colours: null as Colours | null,
    at: 0,
  });

  useFrame((dt, now) => {
    const c = canvas.current;
    if (!c || !c.clientWidth) return;
    const s = st.current;
    if (!s.colours || now - s.at > 2000) {
      s.colours = readColours(c);
      s.at = now;
    }
    const col = s.colours;
    const m = meters.smooth;
    const raw = meters.raw;
    const song = feltMode(getState()) === "song";
    const quiet = calm.matches;
    const p = picture;
    const t = livePosition();
    // A seek or a new song: don't replay everything in between.
    if (s.lastT < 0 || t < s.lastT || t - s.lastT > 0.5) s.lastT = t;

    const voice = song ? Math.min(1, m.voice * 2.4) : 0;
    const inst = song ? Math.min(1, m.instrument * 2.6) : Math.min(1, Math.max(m.music_l, m.music_r) * 0.8);
    const bass = Math.min(1, song ? m.bass * 1.6 : Math.max(m.sub * 1.4, m.bass * 1.6));
    s.t += dt;
    s.bass += (bass - s.bass) * (1 - Math.exp(-dt / 0.08));
    const lr = m.music_l + m.music_r > 0.02 ? (m.music_r - m.music_l) / (m.music_l + m.music_r) : 0;
    s.lean += (lr - s.lean) * (1 - Math.exp(-dt / 0.4));

    // The sung pitch, gliding between notes the way a voice does.
    const n = p?.has_notes ? noteAt(p.voice, t) : null;
    if (n) s.pitchNow += (pitchY(n[2], p!.voice_range) - s.pitchNow) * (1 - Math.exp(-dt / 0.06));

    // Beats swell the glow, bars more; drum hits send rings by kind.
    const ring = (kinds: number, strength: number) => {
      if (s.rings.length > 14) return;
      if (kinds & KICK) s.rings.push({ r: 0.1, a: 0.75 * strength, w: 4, speed: 0.55, squash: 0.62 });
      else if (kinds & SNARE) s.rings.push({ r: 0.06, a: 0.6 * strength, w: 1.6, speed: 1.3, squash: 0.62 });
      else if (kinds & HAT) s.rings.push({ r: 0.03, a: 0.25 * strength, w: 1, speed: 1.8, squash: 1 });
    };
    if (p && p.beats.length) {
      for (let i = lowerBound(p.beats, s.lastT, (x) => x); i < p.beats.length && p.beats[i] <= t; i++) {
        if (p.beats[i] <= s.lastT) continue;
        const bar = lowerBound(p.downbeats, p.beats[i] - 0.02, (x) => x);
        s.pulse = Math.max(s.pulse, Math.abs((p.downbeats[bar] ?? -1) - p.beats[i]) < 0.04 ? 1 : 0.55);
      }
      for (let i = lowerBound(p.drums, s.lastT, (d) => d[0]); i < p.drums.length && p.drums[i][0] <= t; i++) {
        if (p.drums[i][0] > s.lastT) ring(p.drums[i][1], quiet ? 0.5 : 1);
      }
    } else {
      const drum = Math.min(1, song ? raw.drums * 2.2 : raw.kick);
      if (drum > 0.35 && drum > s.lastDrum + 0.15) ring(KICK, drum * (quiet ? 0.5 : 1));
      s.lastDrum = drum;
    }
    s.lastT = t;
    s.pulse *= Math.exp(-dt / 0.18);

    s.acc += dt * 120;
    while (s.acc >= 1) {
      s.acc -= 1;
      s.level[s.head] = voice;
      s.pitch[s.head] = s.pitchNow;
      s.head = (s.head + 1) % RIBBON;
    }

    const want = Math.round(MOTES * (quiet ? 0.4 : 1) * (0.25 + inst * 0.75));
    while (s.motes.length < want) {
      const a = Math.random() * Math.PI * 2;
      const d = 0.15 + Math.random() * 0.55;
      s.motes.push({ x: Math.cos(a) * d, y: Math.sin(a) * d * 0.6, vx: (Math.random() - 0.5) * 0.03, vy: -0.01 - Math.random() * 0.03, r: 0.6 + Math.random() * 1.8, life: 0 });
    }

    const { g, W, H } = fit(c);
    const cx = W / 2 + s.lean * W * 0.12;
    const cy = H / 2;
    const unit = Math.min(W, H);

    // Bass: a deep glow that breathes, swelling on the beat.
    const br = unit * (0.3 + s.bass * 0.36 + s.pulse * (quiet ? 0.02 : 0.07));
    const bg = g.createRadialGradient(cx, cy, 0, cx, cy, br);
    bg.addColorStop(0, rgba(col.bass, 0.2 + s.bass * 0.5 + s.pulse * 0.12));
    bg.addColorStop(0.55, rgba(col.bass, 0.08 + s.bass * 0.2));
    bg.addColorStop(1, rgba(col.bass, 0));
    g.fillStyle = bg;
    g.fillRect(0, 0, W, H);

    g.globalCompositeOperation = "lighter";
    const speed = quiet ? 0.4 : 1;
    s.motes = s.motes.filter((q, i) => {
      q.life += dt;
      q.x += (q.vx + s.lean * 0.01) * dt * speed * (0.6 + inst);
      q.y += q.vy * dt * speed * (0.6 + inst);
      const out = Math.abs(q.x) > 0.8 || q.y < -0.55 || (i >= want && Math.random() < dt * 2);
      if (out) return false;
      const a = Math.min(1, q.life / 0.8) * (0.18 + inst * 0.7) * (0.6 + 0.4 * Math.sin(s.t * 2 + i));
      g.fillStyle = rgba(col.inst, a);
      g.beginPath();
      g.arc(cx + q.x * W * 0.6, cy + q.y * H, q.r * (1 + inst), 0, Math.PI * 2);
      g.fill();
      return true;
    });

    s.rings = s.rings.filter((r) => {
      r.r += dt * r.speed * (quiet ? 0.4 : 1);
      r.a -= dt * (quiet ? 0.6 : 1.2);
      if (r.a <= 0) return false;
      g.strokeStyle = rgba(col.drums, r.a);
      g.lineWidth = r.w;
      g.beginPath();
      g.ellipse(cx, cy, r.r * unit, r.r * unit * r.squash, 0, 0, Math.PI * 2);
      g.stroke();
      return true;
    });

    // Voice: a ribbon at the height of the sung pitch, newest at the right,
    // as thick as the singing is loud. Without notes it stays in the middle.
    const left = W * 0.06;
    const span = W * 0.88;
    const yOf = (pitch: number) => cy + (0.5 - pitch) * H * 0.55;
    for (let strand = 0; strand < 3; strand++) {
      const off = (strand - 1) * 3;
      g.beginPath();
      for (let k = 0; k < RIBBON; k++) {
        const i = (s.head + k) % RIBBON;
        const v = s.level[i];
        const x = left + (k / (RIBBON - 1)) * span;
        const shimmer = quiet ? 0 : Math.sin(k * 0.08 + s.t * 2 + strand * 2.1) * v * 6;
        const y = yOf(s.pitch[i]) + off * (0.5 + v) + shimmer;
        if (k === 0) g.moveTo(x, y);
        else g.lineTo(x, y);
      }
      const a = 0.06 + voice * (0.85 - strand * 0.2);
      const fade = g.createLinearGradient(left, 0, left + span, 0);
      fade.addColorStop(0, rgba(col.voice, 0));
      fade.addColorStop(0.25, rgba(col.voice, a * 0.6));
      fade.addColorStop(0.92, rgba(col.voice, a));
      fade.addColorStop(1, rgba(col.voice, 0));
      g.strokeStyle = fade;
      g.lineWidth = 1 + voice * (4 - strand);
      g.lineCap = "round";
      g.lineJoin = "round";
      g.shadowColor = rgba(col.voice, 0.8);
      g.shadowBlur = strand === 1 ? voice * 14 : 0;
      g.stroke();
    }
    g.shadowBlur = 0;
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
        ["--c-voice", "Voice", "the ribbon: higher when the singing goes up"],
        ["--c-inst", "Instruments", "the drifting light"],
        ["--c-bass", "Bass", "the glow: it swells on each beat"],
        ["--c-drums", "Drums", "rings: wide for kicks, quick for snares, small for hi-hats"],
      ]
    : [
        ["--c-inst", "Music", "the drifting light"],
        ["--c-bass", "Bass", "the glow: it swells on each beat"],
        ["--c-drums", "Drums", "rings: wide for kicks, quick for snares, small for hi-hats"],
      ];
  return (
    <div className="music-legend">
      {parts.map(([c, name, what]) => (
        <span key={name} title={`${name}: ${what}`}>
          <i style={{ background: `var(${c})` }} />
          {name}
        </span>
      ))}
    </div>
  );
}
