// The song drawn without a controller: the same layers the controller
// carries, each with one look. Bass is a slow glow that breathes in the
// middle, the voice a ribbon that flows through it, instruments are light
// drifting around, and every drum hit sends out a ring. Left and right lean
// the picture the way the sound does. Canvas only, from the shared meters.
import { useRef } from "react";
import { feltMode } from "../lib/listen";
import { getState, meters } from "../lib/store";
import { useFrame } from "./Controls";

const calm = matchMedia("(prefers-reduced-motion: reduce)");
const RIBBON = 240;
const MOTES = 90;

type Mote = { x: number; y: number; vx: number; vy: number; r: number; life: number };
type Ring = { r: number; a: number; w: number };

function cssColour(el: Element, name: string, fallback: string) {
  return getComputedStyle(el).getPropertyValue(name).trim() || fallback;
}

/** "#rrggbb" plus an alpha, as rgba(). */
function rgba(hex: string, a: number) {
  const h = hex.replace("#", "");
  if (h.length !== 6) return hex;
  const n = parseInt(h, 16);
  return `rgba(${(n >> 16) & 255},${(n >> 8) & 255},${n & 255},${Math.max(0, Math.min(1, a))})`;
}

export function MusicScene() {
  const canvas = useRef<HTMLCanvasElement>(null);
  const st = useRef({
    ribbon: new Float32Array(RIBBON),
    head: 0,
    acc: 0,
    motes: [] as Mote[],
    rings: [] as Ring[],
    lastDrum: 0,
    lean: 0,
    bass: 0,
    t: 0,
    colours: null as null | { voice: string; inst: string; bass: string; drums: string },
    coloursAt: 0,
  });

  useFrame((dt, now) => {
    const c = canvas.current;
    if (!c) return;
    const s = st.current;
    const dpr = window.devicePixelRatio || 1;
    const W = c.clientWidth;
    const H = c.clientHeight;
    if (!W || !H) return;
    if (c.width !== Math.round(W * dpr) || c.height !== Math.round(H * dpr)) {
      c.width = Math.round(W * dpr);
      c.height = Math.round(H * dpr);
    }
    // Theme colours, read now and then so a theme change shows.
    if (!s.colours || now - s.coloursAt > 2000) {
      s.colours = {
        voice: cssColour(c, "--c-voice", "#ff3d7f"),
        inst: cssColour(c, "--c-inst", "#ffb4c8"),
        bass: cssColour(c, "--c-bass", "#d3162f"),
        drums: cssColour(c, "--c-drums", "#f4ecea"),
      };
      s.coloursAt = now;
    }
    const col = s.colours;
    const m = meters.smooth;
    const raw = meters.raw;
    const song = feltMode(getState()) === "song";
    // Outside Song mode there are no separate layers: the bass is the low
    // end, the drums are the kicks and the music's level stands in for the rest.
    const voice = song ? Math.min(1, m.voice * 2.4) : 0;
    const inst = song ? Math.min(1, m.instrument * 2.6) : Math.min(1, Math.max(m.music_l, m.music_r) * 0.8);
    const bass = Math.min(1, (song ? m.bass * 1.6 : Math.max(m.sub * 1.4, m.bass * 1.6)));
    const drum = Math.min(1, song ? raw.drums * 2.2 : raw.kick);
    const quiet = calm.matches;
    s.t += dt;
    s.bass += (bass - s.bass) * (1 - Math.exp(-dt / 0.08));
    const lr = m.music_l + m.music_r > 0.02 ? (m.music_r - m.music_l) / (m.music_l + m.music_r) : 0;
    s.lean += (lr - s.lean) * (1 - Math.exp(-dt / 0.4));

    // The voice ribbon keeps about two seconds of history.
    s.acc += dt * 120;
    while (s.acc >= 1) {
      s.acc -= 1;
      s.ribbon[s.head] = voice;
      s.head = (s.head + 1) % RIBBON;
    }

    // A drum hit: a rising edge sends a ring out.
    if (drum > 0.35 && drum > s.lastDrum + 0.15 && s.rings.length < 12) {
      s.rings.push({ r: 0.12, a: Math.min(1, drum) * (quiet ? 0.35 : 0.7), w: 1.5 + drum * 3 });
    }
    s.lastDrum = drum;

    // Instruments: light that drifts, more of it and brighter when they play.
    const want = Math.round(MOTES * (quiet ? 0.4 : 1) * (0.25 + inst * 0.75));
    while (s.motes.length < want) {
      const a = Math.random() * Math.PI * 2;
      const d = 0.15 + Math.random() * 0.55;
      s.motes.push({ x: Math.cos(a) * d, y: Math.sin(a) * d * 0.6, vx: (Math.random() - 0.5) * 0.03, vy: -0.01 - Math.random() * 0.03, r: 0.6 + Math.random() * 1.8, life: 0 });
    }

    const g = c.getContext("2d")!;
    g.setTransform(dpr, 0, 0, dpr, 0, 0);
    g.clearRect(0, 0, W, H);
    const cx = W / 2 + s.lean * W * 0.12;
    const cy = H / 2;
    const unit = Math.min(W, H);

    // Bass: a deep glow that breathes.
    const br = unit * (0.32 + s.bass * 0.38);
    const bg = g.createRadialGradient(cx, cy, 0, cx, cy, br);
    bg.addColorStop(0, rgba(col.bass, 0.2 + s.bass * 0.55));
    bg.addColorStop(0.55, rgba(col.bass, 0.08 + s.bass * 0.2));
    bg.addColorStop(1, rgba(col.bass, 0));
    g.fillStyle = bg;
    g.fillRect(0, 0, W, H);

    // Instruments: drifting light.
    g.globalCompositeOperation = "lighter";
    const speed = quiet ? 0.4 : 1;
    s.motes = s.motes.filter((p, i) => {
      p.life += dt;
      p.x += (p.vx + s.lean * 0.01) * dt * speed * (0.6 + inst);
      p.y += p.vy * dt * speed * (0.6 + inst);
      const fadeIn = Math.min(1, p.life / 0.8);
      const out = Math.abs(p.x) > 0.8 || p.y < -0.55 || (i >= want && Math.random() < dt * 2);
      if (out) return false;
      const a = fadeIn * (0.18 + inst * 0.7) * (0.6 + 0.4 * Math.sin(s.t * 2 + i));
      g.fillStyle = rgba(col.inst, a);
      g.beginPath();
      g.arc(cx + p.x * W * 0.6, cy + p.y * H, p.r * (1 + inst), 0, Math.PI * 2);
      g.fill();
      return true;
    });

    // Drums: rings that spread and fade.
    s.rings = s.rings.filter((r) => {
      r.r += dt * (quiet ? 0.35 : 0.9);
      r.a -= dt * (quiet ? 0.6 : 1.1);
      if (r.a <= 0) return false;
      g.strokeStyle = rgba(col.drums, r.a);
      g.lineWidth = r.w;
      g.beginPath();
      g.ellipse(cx, cy, r.r * unit, r.r * unit * 0.62, 0, 0, Math.PI * 2);
      g.stroke();
      return true;
    });

    // Voice: a ribbon through the middle, newest on the right, its
    // thickness the singing. Three strands so it reads as silk, not a graph.
    const left = W * 0.06;
    const span = W * 0.88;
    for (let strand = 0; strand < 3; strand++) {
      const phase = strand * 2.1;
      const amp = 0.55 + strand * 0.25;
      g.beginPath();
      for (let k = 0; k < RIBBON; k++) {
        const v = s.ribbon[(s.head + k) % RIBBON];
        const x = left + (k / (RIBBON - 1)) * span;
        const wave = Math.sin(k * 0.045 + s.t * (quiet ? 0.6 : 1.6) + phase);
        const y = cy + wave * v * H * 0.22 * amp;
        if (k === 0) g.moveTo(x, y);
        else g.lineTo(x, y);
      }
      // Fades in from the left and out at the right edge, glowing while sung.
      const a = 0.06 + voice * (0.85 - strand * 0.2);
      const fade = g.createLinearGradient(left, 0, left + span, 0);
      fade.addColorStop(0, rgba(col.voice, 0));
      fade.addColorStop(0.25, rgba(col.voice, a * 0.6));
      fade.addColorStop(0.9, rgba(col.voice, a));
      fade.addColorStop(1, rgba(col.voice, 0));
      g.strokeStyle = fade;
      g.lineWidth = 1 + voice * (4 - strand);
      g.lineCap = "round";
      g.shadowColor = rgba(col.voice, 0.8);
      g.shadowBlur = strand === 0 ? voice * 14 : 0;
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

/** What each part of the picture is, in the colours the scene uses. */
export function MusicLegend({ song }: { song: boolean }) {
  const parts = song
    ? [
        ["--c-voice", "Voice", "the ribbon"],
        ["--c-inst", "Instruments", "the drifting light"],
        ["--c-bass", "Bass", "the glow"],
        ["--c-drums", "Drums", "the rings"],
      ]
    : [
        ["--c-inst", "Music", "the drifting light"],
        ["--c-bass", "Bass", "the glow"],
        ["--c-drums", "Kicks", "the rings"],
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
