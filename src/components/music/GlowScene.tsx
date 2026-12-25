// Glow: the song as a calm picture. The voice is a ribbon that follows the sung pitch, the bass a
// glow that swells on each beat, drum hits burst out by kind, instruments drift as light. Without
// the song's picture it reads the live meters, so "Any sound" still moves.
import { useRef } from "react";
import { feltMode } from "../../lib/listen";
import { calm } from "../../lib/motion";
import { getState, livePosition, meters } from "../../lib/store";
import { MUSIC } from "../../lib/colours";
import type { Picture } from "../../lib/types";
import { useFrame } from "../../lib/frames";
import { fit, HAT, KICK, lowerBound, noteAt, pitchY, rgba, SNARE } from "./draw";
import { tx } from "../../i18n";

const TRAIL = 180; // samples at 60 a second: three seconds each way
const MOTES = 70;

type Mote = { x: number; y: number; vx: number; vy: number; r: number; life: number };
type Burst = { kind: "kick" | "snare" | "hat"; age: number; strength: number; x: number; y: number; sparks: { a: number; v: number }[] };

/** How long each kind of burst lasts (s). */
const LIFE = { kick: 0.45, snare: 0.35, hat: 0.25 };

const fresh = () => ({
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

/** The voice: one ribbon leaving the middle to both sides. Its height is the
 *  pitch, its thickness how loud the singing is; older singing fades out. */
function drawRibbon(g: CanvasRenderingContext2D, s: ReturnType<typeof fresh>, voice: number, cx: number, headY: number, yOf: (pitch: number) => number, reach: number) {
  const step = 3;
  const pts: { d: number; y: number; w: number; a: number }[] = [];
  for (let k = 0; k < TRAIL; k += step) {
    const i = (s.head - k + TRAIL) % TRAIL;
    const v = s.level[i];
    const age = k / TRAIL;
    pts.push({ d: age * reach, y: yOf(s.pitch[i]), w: 0.8 + v * 16 * (1 - age * 0.5), a: v });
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
    const fade = g.createLinearGradient(cx, 0, cx + side * reach, 0);
    fade.addColorStop(0, rgba(MUSIC.voice, 0.95));
    fade.addColorStop(0.5, rgba(MUSIC.voice, 0.5));
    fade.addColorStop(1, rgba(MUSIC.voice, 0));
    g.fillStyle = fade;
    g.shadowColor = rgba(MUSIC.voice, 0.7);
    g.shadowBlur = 8 + voice * 10;
    g.fill();
  }
  g.shadowBlur = 0;
  g.globalCompositeOperation = "lighter";
  // The point it all comes from.
  g.fillStyle = rgba(MUSIC.voice, 0.35 + voice * 0.65);
  g.shadowColor = MUSIC.voice;
  g.shadowBlur = 10 + voice * 20;
  g.beginPath();
  g.arc(cx, headY, 3 + voice * 6, 0, Math.PI * 2);
  g.fill();
  g.shadowBlur = 0;
}

/** A drum hit: a soft flash for kicks, sparks for snares, a twinkle for hats. */
function drawBurst(g: CanvasRenderingContext2D, b: Burst, unit: number) {
  const f = b.age / LIFE[b.kind];
  if (b.kind === "kick") {
    const r = unit * (0.06 + f * 0.22);
    const kg = g.createRadialGradient(b.x, b.y, 0, b.x, b.y, r);
    kg.addColorStop(0, rgba(MUSIC.drums, 0.45 * b.strength * (1 - f)));
    kg.addColorStop(0.7, rgba(MUSIC.drums, 0.16 * b.strength * (1 - f)));
    kg.addColorStop(1, rgba(MUSIC.drums, 0));
    g.fillStyle = kg;
    g.beginPath();
    g.arc(b.x, b.y, r, 0, Math.PI * 2);
    g.fill();
  } else {
    g.fillStyle = rgba(MUSIC.drums, (b.kind === "snare" ? 0.9 : 0.6) * b.strength * (1 - f));
    for (const sp of b.sparks) {
      const d = unit * sp.v * (b.kind === "snare" ? 0.22 : 0.12) * f;
      g.beginPath();
      g.arc(b.x + Math.cos(sp.a) * d, b.y + Math.sin(sp.a) * d * 0.7, b.kind === "snare" ? 1.8 : 1.2, 0, Math.PI * 2);
      g.fill();
    }
  }
}

/** Everything starts from one point in the middle, at the height of the sung pitch. */
export function GlowScene({ picture }: { picture: Picture | null }) {
  const canvas = useRef<HTMLCanvasElement>(null);
  const st = useRef<ReturnType<typeof fresh>>(null);

  // Its light drifts in silence too.
  useFrame((dt) => {
    const c = canvas.current;
    if (!c || !c.clientWidth) return;
    const s = (st.current ??= fresh());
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

    drawRibbon(g, s, voice, cx, headY, yOf, W * 0.47);

    const bursting = dt * (quiet ? 0.6 : 1);
    s.bursts = s.bursts.filter((b) => (b.age += bursting) < LIFE[b.kind]);
    for (const b of s.bursts) drawBurst(g, b, unit);
    g.globalCompositeOperation = "source-over";
  }, true);

  return (
    <div className="music-scene">
      <canvas ref={canvas} />
    </div>
  );
}

/** What each part of the Glow picture is, in its colours. */
export function MusicLegend({ song }: { song: boolean }) {
  const parts = [
    ...(song ? [[MUSIC.voice, tx("Voice"), tx("the ribbon, higher for high notes")]] : []),
    [MUSIC.inst, song ? tx("Instruments") : tx("Music"), tx("the drifting light")],
    [MUSIC.bass, tx("Bass"), tx("the glow, on each beat")],
    [MUSIC.drums, tx("Drums"), tx("bursts from the middle: a soft flash for kicks, sparks for snares, a twinkle for hi-hats")],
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
