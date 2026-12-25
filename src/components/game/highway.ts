// The picture of the game, on a canvas: notes coming towards the hit line, in a field of dots
// that breathes with each hand's haptics and ripples from a hit. The engine judges and sends the
// song's clock.
import { calm } from "../../lib/motion";
import { meters } from "../../lib/store";
import { coloursNow, themeColour } from "../../lib/theme";
import type { Chart, Hit, Judgment } from "../../lib/game";
import { DEFAULT_PAD, LANES, lookSize, outline, padLook, symbol, type Look } from "./buttons";
import { tx, upper } from "../../i18n";

/** How far ahead notes are seen (s). */
const AHEAD = { easy: 2.3, medium: 2.1, hard: 1.8, expert: 1.6 };
/** How much smaller things get towards the far end. */
const DEPTH = 1.5;
/** The picture is on the screen about this much (s) after it's drawn. */
const SCREEN = 0.012;
const DOT = 24;
/** No dots behind the words at the top: they come in from here down (px). */
const CLEAR = 330;
const WORDS: Record<Judgment, string> = { perfect: tx("Perfect"), great: tx("Great"), good: tx("Good"), miss: tx("Missed") };

const TOKENS = ["--bg", "--surface", "--surface-2", "--line", "--line-strong", "--text", "--text-2", "--text-3", "--accent", "--dot-off", "--font-display", "--mono", "--font", "--note-ink-light", "--note-ink-dark", "--on-accent", "--c-bass", "--c-inst", "--c-voice", "--c-drums"] as const;

const clamp = (v: number, a: number, b: number) => Math.min(b, Math.max(a, v));

interface Burst {
  lane: number;
  at: number;
  perfect: boolean;
}

export class Highway {
  private ctx: CanvasRenderingContext2D;
  private raf = 0;
  private resize: ResizeObserver;
  private w = 0;
  private h = 0;
  private css: Record<string, string> = {};
  private theme: string | undefined;

  private last = 0;
  /** The song time that's drawn now. */
  now: number;
  /** What the engine said last: this song time at this moment here (ms). */
  private anchor: { time: number; at: number; playing: boolean };
  /** Smallest difference between this window's clock and the engine's. */
  private clock = Infinity;

  private state: (Judgment | undefined)[];
  private first = 0;
  private held = [false, false, false, false];
  private flash = [0, 0, 0, 0];
  private bursts: Burst[] = [];
  private word: { text: string; note: string; at: number; miss: boolean } | null = null;
  private errors: number[] = [];
  private combo = 0;
  private comboAt = 0;
  private rail = 0;
  private bars: Set<number>;
  /** What each lane's notes look like: the button or key that plays it. */
  private looks: Look[] = DEFAULT_PAD.map(padLook);

  setLooks(looks: Look[]) {
    this.looks = looks;
  }

  constructor(
    private canvas: HTMLCanvasElement,
    private chart: Chart,
    private speed: number,
    private onFrame: (now: number) => void,
  ) {
    this.ctx = canvas.getContext("2d")!;
    this.now = chart.start - 3;
    this.anchor = { time: this.now, at: performance.now(), playing: false };
    this.state = new Array(chart.notes.length);
    this.bars = new Set(chart.downbeats.map((t) => Math.round(t * 50)));
    this.resize = new ResizeObserver(() => this.measure());
    this.resize.observe(canvas);
    this.measure();
    const loop = (t: number) => {
      this.raf = requestAnimationFrame(loop);
      const dt = clamp((t - this.last) / 1000, 0, 0.1);
      this.last = t;
      this.step(dt);
      this.draw(t / 1000);
      this.onFrame(this.now);
    };
    this.raf = requestAnimationFrame(loop);
  }

  destroy() {
    cancelAnimationFrame(this.raf);
    this.resize.disconnect();
  }

  /** The song was at `time` when the engine's clock said `atMs`. */
  setTime(time: number, atMs: number, playing: boolean) {
    const t = performance.now();
    // The quickest event so far tells how the two clocks compare.
    this.clock = Math.min(this.clock + 0.002, t - atMs);
    this.anchor = { time, at: atMs + this.clock, playing };
  }

  press(lane: number, down: boolean) {
    this.held[lane] = down;
  }

  judge(hit: Hit, combo: number) {
    const t = performance.now() / 1000;
    this.state[hit.index] = hit.judgment;
    this.combo = combo;
    this.comboAt = t;
    const miss = hit.judgment === "miss";
    const err = hit.error_ms ?? 0;
    const note = hit.judgment === "great" || hit.judgment === "good" ? (err > 0 ? tx("late") : tx("early")) : "";
    this.word = { text: WORDS[hit.judgment], note, at: t, miss };
    if (miss) return;
    this.flash[hit.lane] = 1;
    this.bursts.push({ lane: hit.lane, at: t, perfect: hit.judgment === "perfect" });
    this.errors.push(err);
    if (this.errors.length > 12) this.errors.shift();
  }

  private measure() {
    const r = this.canvas.getBoundingClientRect();
    const d = window.devicePixelRatio || 1;
    this.w = r.width;
    this.h = r.height;
    this.canvas.width = Math.round(r.width * d);
    this.canvas.height = Math.round(r.height * d);
    this.ctx.setTransform(d, 0, 0, d, 0, 0);
  }

  private step(dt: number) {
    const a = this.anchor;
    // Without news for a while, wait.
    const since = clamp((performance.now() - a.at) / 1000 + SCREEN, 0, 0.25);
    const target = a.time + (a.playing ? since : 0);
    const err = target - this.now;
    if (Math.abs(err) < 0.3) {
      // Never jump: run a little faster or slower until it's right.
      const pull = clamp(err * 5, -0.6, 0.6);
      this.now += dt * ((a.playing ? 1 : 0) + pull);
    } else if (err < 0 && err > -5) {
      // Going back after a pause.
      this.now += err * Math.min(1, dt * 7);
    } else {
      this.now = target;
    }
    for (let l = 0; l < 4; l++) this.flash[l] = Math.max(0, this.flash[l] - dt * 4);
    const goal = this.combo >= 30 ? 1 : (this.combo % 10) / 10;
    this.rail += (goal - this.rail) * Math.min(1, dt * 10);
    const t = performance.now() / 1000;
    this.bursts = this.bursts.filter((b) => t - b.at < 0.9);
  }

  private colors() {
    const theme = coloursNow();
    if (theme === this.theme && this.css["--bg"]) return;
    this.theme = theme;
    for (const k of TOKENS) this.css[k] = themeColour(k);
  }

  private draw(t: number) {
    const { ctx, w: W, h: H, css, chart, now } = this;
    if (!W || !H) return;
    this.colors();
    const c = (k: (typeof TOKENS)[number]) => css[k];

    // The road: a plane that gets smaller towards a point above the window.
    const hitY = H - clamp(H * 0.16, 108, 168);
    const farY = clamp(H * 0.13, 76, 150);
    const far = 1 / (1 + DEPTH);
    const top = (farY - hitY * far) / (1 - far);
    const cx = W / 2;
    const road = clamp(Math.min(W * 0.52, H * 1.02), 440, 980);
    const lane = road / 4.12;
    const half = road / 2;
    const gap = road * 0.015;
    const s = (z: number) => 1 / (1 + Math.max(z, -0.45) * DEPTH);
    const y = (k: number) => top + (hitY - top) * k;
    /** From the middle of the road (px at the hit line) to the window. */
    const x = (u: number, k: number) => cx + u * k;
    const mid = (l: number) => (l - 1.5) * lane + (l < 2 ? -gap : gap);
    const ahead = AHEAD[chart.difficulty] / this.speed;
    const near = s(-0.4);
    const quad = (u0: number, u1: number, k0: number, k1: number) => {
      ctx.beginPath();
      ctx.moveTo(x(u0, k0), y(k0));
      ctx.lineTo(x(u1, k0), y(k0));
      ctx.lineTo(x(u1, k1), y(k1));
      ctx.lineTo(x(u0, k1), y(k1));
      ctx.closePath();
    };

    ctx.globalAlpha = 1;
    ctx.clearRect(0, 0, W, H);
    this.field(t, { cx, half, hitY, farY, x, y, top, mid });

    // Surface, and the lanes whose button is down.
    ctx.fillStyle = c("--surface");
    quad(-half, half, near, far);
    ctx.fill();
    for (let l = 0; l < 4; l++) {
      const on = Math.max(this.held[l] ? 0.13 : 0, this.flash[l] * 0.2);
      if (!on) continue;
      ctx.globalAlpha = on;
      ctx.fillStyle = c(LANES[l].color as "--c-bass");
      quad(mid(l) - lane / 2, mid(l) + lane / 2, 1, far);
      ctx.fill();
    }
    // The far end goes over into the dots.
    ctx.globalAlpha = 1;
    ctx.fillStyle = c("--surface");
    const step = (road * far) / 26;
    for (let r = 0; r < 4; r++) {
      ctx.beginPath();
      for (let i = 0; i < 26; i++) {
        const px = cx - half * far + (i + 0.5) * step;
        const py = farY - (r + 0.55) * step;
        const rad = step * (0.46 - r * 0.1);
        ctx.moveTo(px + rad, py);
        ctx.arc(px, py, rad, 0, 7);
      }
      ctx.fill();
    }

    // Lines: between the buttons, then beats and bars.
    ctx.lineWidth = 1;
    ctx.strokeStyle = c("--line");
    for (const u of [mid(0) + lane / 2, mid(1) + lane / 2, mid(2) - lane / 2, mid(2) + lane / 2]) {
      ctx.beginPath();
      ctx.moveTo(x(u, near), y(near));
      ctx.lineTo(x(u, far), y(far));
      ctx.stroke();
    }
    for (const b of chart.beats) {
      const z = (b - now) / ahead;
      if (z < -0.3) continue;
      if (z > 1) break;
      const k = s(z);
      const bar = this.bars.has(Math.round(b * 50));
      ctx.globalAlpha = clamp((1 - z) * 5, 0, 1);
      ctx.strokeStyle = c(bar ? "--line-strong" : "--line");
      ctx.lineWidth = (bar ? 3 : 1.5) * k;
      ctx.beginPath();
      ctx.moveTo(x(-half, k), y(k));
      ctx.lineTo(x(half, k), y(k));
      ctx.stroke();
    }
    ctx.globalAlpha = 1;

    // The edges fill up towards the next multiplier.
    for (const side of [-1, 1]) {
      const edge = (from: number, to: number, color: string) => {
        const [k0, k1] = [s(from), s(to)];
        ctx.fillStyle = color;
        ctx.beginPath();
        ctx.moveTo(x(side * half, k0), y(k0));
        ctx.lineTo(x(side * (half + 9), k0), y(k0));
        ctx.lineTo(x(side * (half + 9), k1), y(k1));
        ctx.lineTo(x(side * half, k1), y(k1));
        ctx.fill();
      };
      edge(-0.4, 1, c("--line-strong"));
      if (this.rail > 0.01) edge(-0.4, this.rail * 1.4 - 0.4, c("--accent"));
    }

    this.middle(t, { cx, road, y, farY });

    // Long notes, then the hit line with its buttons, then the notes.
    const notes = chart.notes;
    while (this.first < notes.length && notes[this.first].time + notes[this.first].hold < now - 1.2) this.first++;
    // After a step back there may be earlier ones again.
    while (this.first > 0 && notes[this.first - 1].time + notes[this.first - 1].hold > now - 1.2) this.first--;
    for (let i = this.first; i < notes.length; i++) {
      const n = notes[i];
      const z = (n.time - now) / ahead;
      if (z > 1) break;
      if (!n.hold) continue;
      const got = this.state[i];
      const hit = got && got !== "miss";
      const end = (n.time + n.hold - now) / ahead;
      const from = hit ? Math.max(0, z) : z;
      if (end <= from) continue;
      const on = hit && this.held[n.lane];
      ctx.globalAlpha = on ? 0.95 : got ? 0.18 : 0.5;
      ctx.fillStyle = c(LANES[n.lane].color as "--c-bass");
      const wide = lane * (on ? 0.2 : 0.16);
      quad(mid(n.lane) - wide, mid(n.lane) + wide, s(from), s(Math.min(1, end)));
      ctx.fill();
    }
    ctx.globalAlpha = 1;

    ctx.strokeStyle = c("--text-3");
    ctx.lineWidth = 2;
    ctx.beginPath();
    ctx.moveTo(cx - half, hitY);
    ctx.lineTo(cx + half, hitY);
    ctx.stroke();
    for (let l = 0; l < 4; l++) this.target(l, x(mid(l), 1), hitY, lane);

    for (let i = Math.min(notes.length, this.ahead(now + ahead)) - 1; i >= this.first; i--) {
      const n = notes[i];
      const got = this.state[i];
      if (got && got !== "miss") continue;
      const z = (n.time - now) / ahead;
      const k = s(z);
      if (y(k) > H + 60) continue;
      const alpha = got === "miss" ? clamp(0.35 + z * 2, 0, 0.35) : clamp((1 - z) * 7, 0, 1);
      if (alpha <= 0) continue;
      this.note(n.lane, x(mid(n.lane), k), y(k), lane * k, alpha);
    }

    for (const b of this.bursts) this.burst(b, t, x(mid(b.lane), 1), hitY, lane);
    this.timing(cx, hitY + (H - hitY) * 0.66);
  }

  /** The number of notes before this time. */
  private ahead(time: number) {
    let i = this.first;
    while (i < this.chart.notes.length && this.chart.notes[i].time <= time) i++;
    return i;
  }

  private field(
    t: number,
    g: { cx: number; half: number; hitY: number; farY: number; top: number; mid: (l: number) => number; x: (u: number, k: number) => number; y: (k: number) => number },
  ) {
    const { ctx, w: W, h: H, css } = this;
    const m = meters.smooth;
    const still = calm.matches;
    const groups: Path2D[] = [new Path2D(), new Path2D(), new Path2D(), new Path2D()];
    const plain = new Path2D();
    const cols = Math.ceil(W / DOT / 2) + 1;
    for (let side = -1; side <= 1; side += 2) {
      const level = clamp(side < 0 ? m.out_l : m.out_r, 0, 1);
      for (let i = 0; i < cols; i++) {
        const px = g.cx + side * (i + 0.5) * DOT;
        for (let j = Math.floor(CLEAR / DOT); j * DOT < H + DOT; j++) {
          const py = (j + 0.5) * DOT;
          const there = clamp((py - CLEAR) / 170, 0.15, 1);
          const k = (py - g.top) / (g.hitY - g.top);
          const off = Math.abs(px - g.cx) - g.half * k;
          if (py > g.farY && off < 6) continue;
          // Louder near the road, as if it came from there.
          let r = there * (1.5 + level * 5 * Math.exp(-Math.max(0, off) / 170));
          let lane = -1;
          if (!still)
            for (const b of this.bursts) {
              if (b.lane < 2 !== side < 0) continue;
              const age = t - b.at;
              const d = Math.hypot(px - g.x(g.mid(b.lane), 1), (py - g.hitY) * 1.2) - 70 - age * 560;
              if (d > 34 || d < -60) continue;
              const wave = there * (1.5 + (b.perfect ? 4.2 : 2.6) * (1 - age / 0.9) * (1 - Math.abs(d + 13) / 47));
              if (wave > r && age < 0.8) {
                r = wave;
                lane = b.lane;
              }
            }
          const p = lane < 0 ? plain : groups[lane];
          p.moveTo(px + r, py);
          p.arc(px, py, r, 0, 7);
        }
      }
    }
    ctx.fillStyle = css["--dot-off"];
    ctx.fill(plain);
    ctx.globalAlpha = 0.6;
    for (let l = 0; l < 4; l++) {
      ctx.fillStyle = css[LANES[l].color];
      ctx.fill(groups[l]);
    }
    ctx.globalAlpha = 1;
  }

  /** What's written on the road: the countdown, or the streak and the last hit. */
  private middle(t: number, g: { cx: number; road: number; y: (k: number) => number; farY: number }) {
    const { ctx, css, now, chart } = this;
    const at = g.y(0.6);
    ctx.textAlign = "center";
    ctx.textBaseline = "alphabetic";
    const big = (text: string, size: number, color: string, alpha: number) => {
      ctx.globalAlpha = alpha;
      ctx.fillStyle = color;
      ctx.font = `700 ${size}px ${css["--font-display"]}`;
      ctx.fillText(text, g.cx, at);
    };
    const small = (text: string, dy: number, alpha = 1) => {
      ctx.globalAlpha = alpha;
      ctx.fillStyle = css["--text-3"];
      ctx.font = `600 11px ${css["--mono"]}`;
      ctx.fillText(upper(text), g.cx, at + dy);
    };
    const size = g.road * 0.17;
    const until = chart.start - now;
    const next = chart.notes[this.ahead(now)]?.time ?? Infinity;
    if (until > 0) {
      const left = Math.ceil(until);
      // 1 when the number is new, then down to 0.
      const fresh = until - left + 1;
      big(String(left), size * (1.35 + Math.max(0, fresh - 0.75)), css["--text"], clamp(fresh * 3, 0.15, 1));
      small(tx("get ready"), 26);
    } else if (next - now > 3.2 && next < Infinity && (this.first === 0 || now - (chart.notes[this.ahead(now) - 1]?.time ?? 0) > 0.8)) {
      big(String(Math.ceil(next - now)), size, css["--text-2"], 0.9);
      small(tx("until the next note"), 26);
    } else if (this.combo >= 5) {
      const pop = 1 + 0.1 * Math.max(0, 1 - (t - this.comboAt) * 7);
      big(String(this.combo), size * pop, this.combo >= 30 ? css["--accent"] : css["--text-2"], 0.85);
    }
    const w = this.word;
    if (w && until <= 0) {
      const age = t - w.at;
      const alpha = clamp(1.6 - age * 2.2, 0, 1);
      if (alpha > 0) {
        ctx.globalAlpha = alpha;
        ctx.fillStyle = w.miss ? css["--text-3"] : w.text === WORDS.perfect ? css["--accent"] : css["--text"];
        ctx.font = `600 ${Math.round(g.road * 0.05)}px ${css["--font-display"]}`;
        ctx.fillText(w.text, g.cx, at + g.road * 0.07);
        if (w.note) small(w.note, g.road * 0.07 + 18, alpha);
      }
    }
    ctx.globalAlpha = 1;
  }

  /** The outline of a button's notes on a road with lanes this wide. */
  private shape(l: number, lane: number) {
    const look = this.looks[l];
    const [w, h] = lookSize(look);
    return { look, path: new Path2D(outline(look, lane * w, lane * h)), height: lane * h };
  }

  /** Where the notes of a button have to be when it's pressed. */
  private target(l: number, px: number, py: number, lane: number) {
    const { ctx, css } = this;
    const b = LANES[l];
    const { look, path, height } = this.shape(l, lane);
    const down = this.held[l];
    ctx.save();
    ctx.translate(px, py + (down ? 3 : 0));
    ctx.fillStyle = css["--bg"];
    ctx.fill(path);
    const fill = Math.max(down ? 0.55 : 0, this.flash[l]);
    if (fill > 0) {
      ctx.globalAlpha = fill;
      ctx.fillStyle = css[b.color];
      ctx.fill(path);
      ctx.globalAlpha = 1;
    }
    ctx.strokeStyle = css[b.color];
    ctx.lineWidth = 2.5;
    ctx.stroke(path);
    this.glyph(look, height, fill > 0.5 ? css[b.ink] : css[b.color]);
    ctx.restore();
  }

  private note(l: number, px: number, py: number, lane: number, alpha: number) {
    const { ctx, css } = this;
    const b = LANES[l];
    const { look, path, height } = this.shape(l, lane);
    ctx.save();
    ctx.globalAlpha = alpha;
    // Its side, then its top.
    ctx.translate(px, py);
    ctx.fillStyle = css[b.color];
    ctx.fill(path);
    ctx.fillStyle = "rgba(0, 0, 0, 0.45)";
    ctx.fill(path);
    ctx.translate(0, -lane * 0.045);
    ctx.fillStyle = css[b.color];
    ctx.fill(path);
    this.glyph(look, height, css[b.ink]);
    ctx.restore();
  }

  private glyph(look: Look, h: number, color: string) {
    const { ctx, css } = this;
    ctx.fillStyle = ctx.strokeStyle = color;
    const sym = symbol(look, h);
    if (sym) {
      const p = new Path2D(sym.d);
      if (sym.fill) ctx.fill(p);
      else {
        ctx.lineWidth = Math.max(1, h * 0.08);
        ctx.lineJoin = "round";
        ctx.stroke(p);
      }
      return;
    }
    const label = look.kind === "trigger" || look.kind === "cap" ? look.label : "";
    ctx.font = `750 ${h * (label.length > 3 ? 0.3 : 0.5)}px ${css["--font"]}`;
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    ctx.fillText(label, 0, h * 0.03);
  }

  private burst(b: Burst, t: number, px: number, py: number, lane: number) {
    const age = (t - b.at) / 0.42;
    if (age >= 1 || calm.matches) return;
    const { ctx, css } = this;
    const out = 1 - (1 - age) ** 3;
    const ring = (n: number, reach: number, size: number, color: string, turn: number) => {
      ctx.fillStyle = color;
      ctx.beginPath();
      for (let i = 0; i < n; i++) {
        const a = ((i + turn) / n) * Math.PI * 2;
        const qx = px + Math.cos(a) * lane * reach * out;
        const qy = py + Math.sin(a) * lane * reach * 0.62 * out;
        const r = size * lane * (1 - age);
        ctx.moveTo(qx + r, qy);
        ctx.arc(qx, qy, r, 0, 7);
      }
      ctx.fill();
    };
    ring(14, 0.72, 0.04, css[LANES[b.lane].color], 0);
    if (b.perfect) ring(14, 0.5, 0.026, css["--text"], 0.5);
  }

  /** How early or late the last hits were. */
  private timing(cx: number, py: number) {
    const { ctx, css, chart } = this;
    const [perfect, great, good] = chart.windows;
    const px = 112 / good;
    const zone = (ms: number, color: string) => {
      ctx.fillStyle = color;
      ctx.fillRect(cx - ms * px, py - 2, 2 * ms * px, 4);
    };
    zone(good, css["--line"]);
    zone(great, css["--line-strong"]);
    zone(perfect, css["--text-3"]);
    this.errors.forEach((e, i) => {
      const newest = i === this.errors.length - 1;
      ctx.globalAlpha = newest ? 1 : 0.15 + (0.5 * i) / this.errors.length;
      ctx.fillStyle = newest ? css["--accent"] : css["--text"];
      const h = newest ? 18 : 12;
      ctx.fillRect(cx + clamp(e, -good, good) * px - 1.5, py - h / 2, 3, h);
    });
    ctx.globalAlpha = 1;
    ctx.fillStyle = css["--text-3"];
    ctx.font = `600 10px ${css["--mono"]}`;
    ctx.textBaseline = "middle";
    ctx.textAlign = "right";
    ctx.fillText(upper(tx("early")), cx - 124, py);
    ctx.textAlign = "left";
    ctx.fillText(upper(tx("late")), cx + 124, py);
  }
}
