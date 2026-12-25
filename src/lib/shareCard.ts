// Draws a lyric on the song's cover: a still picture, or a moment of a clip where the words light
// up, the cover moves with the kicks and the voice's notes run past.
import type { Lyrics, LyricsWord, Picture, Track } from "./types";
import { tx } from "../i18n";
import { os } from "./os";

export type Shape = "story" | "square";
export const SIZES: Record<Shape, [number, number]> = { story: [1080, 1920], square: [1080, 1080] };

const KICK = 1;
const PINK = "#ff4f8b";
const SERIF = '"New York", ui-serif, "Iowan Old Style", Georgia, serif';
const SANS = '-apple-system, BlinkMacSystemFont, "SF Pro Text", system-ui, sans-serif';

export interface Card {
  track: Track;
  shape: Shape;
  words: LyricsWord[][];
  /** One per line, or empty. */
  translation: string[];
  /** Song seconds the clip goes from and to. */
  from: number;
  to: number;
  picture: Picture | null;
  cover: HTMLImageElement | null;
  logo: HTMLImageElement | null;
}

export function loadImage(url: string | null): Promise<HTMLImageElement | null> {
  if (!url) return Promise.resolve(null);
  return new Promise((done) => {
    const img = new Image();
    // Without it the card couldn't be read back to save it.
    img.crossOrigin = "anonymous";
    img.onload = () => done(img);
    img.onerror = () => done(null);
    img.src = url;
  });
}

/** The shortest and longest clip (s). */
const SHORTEST = 5;
const LONGEST = 30;

/** The words and the time of these lines; `late`: how much later the words
 *  were set to come. Without lines or times, the moment at `now`. */
export function pick(l: Lyrics | null, first: number, last: number, late: number, now: number, duration: number) {
  const lines = l?.lines.slice(first, last + 1) ?? [];
  const timed = l != null && l.timing !== "none" && lines.length > 0;
  const words = lines.map((x) =>
    (x.words.length ? x.words : x.text.split(/\s+/).map((text) => ({ text, start: x.start, end: x.end }))).map((w) =>
      timed ? { text: w.text.trim(), start: w.start + late, end: w.end + late } : { text: w.text.trim(), start: -1, end: -1 },
    ),
  );
  let from = timed ? Math.max(0, lines[0].start + late - 0.6) : Math.max(0, Math.min(now, duration - 8));
  let to = timed ? lines[lines.length - 1].end + late + 0.9 : from + 8;
  to = Math.min(Math.max(to, from + SHORTEST), from + LONGEST);
  if (duration && to > duration) {
    from = Math.max(0, from - (to - duration));
    to = duration;
  }
  return { words, from, to };
}

type Placed = { text: string; x: number; y: number; w: LyricsWord | null };
type Block = { placed: Placed[]; size: number; height: number };

const RTL = /[\u0590-\u08ff\ufb1d-\ufefc]/;

/** Rows of words no wider than `width`, centred or from the left, as large
 *  as fits in `height`. */
function layOut(g: CanvasRenderingContext2D, lines: LyricsWord[][], tr: string[], width: number, height: number, biggest: number, centred: boolean): Block {
  for (let size = biggest; ; size -= 2) {
    const placed: Placed[] = [];
    let y = 0;
    const put = (words: { text: string; w: LyricsWord | null }[], px: number, font: string, glue: string) => {
      g.font = font;
      const space = g.measureText(glue).width;
      let row: { text: string; w: LyricsWord | null; width: number }[] = [];
      let used = 0;
      const flush = () => {
        if (!row.length) return;
        const rtl = RTL.test(row[0].text);
        let x = centred ? -used / 2 : 0;
        for (const r of rtl ? [...row].reverse() : row) {
          placed.push({ text: r.text, x, y: y + px, w: r.w });
          x += r.width + space;
        }
        y += px * 1.22;
        row = [];
        used = 0;
      };
      for (const { text, w } of words) {
        // A word wider than the card goes letter by letter.
        const whole = g.measureText(text).width;
        for (const part of whole > width ? [...text] : [text]) {
          const wide = part === text ? whole : g.measureText(part).width;
          const gap = row.length ? (part === text ? space : 0) : 0;
          if (row.length && used + gap + wide > width) flush();
          used += (row.length ? gap : 0) + wide;
          row.push({ text: part, w, width: wide });
        }
      }
      flush();
    };
    lines.forEach((words, k) => {
      const text = words.map((w) => w.text).join("");
      // Chinese and Japanese don't have spaces between words.
      const glue = /[\u3040-\u30ff\u4e00-\u9fff]/.test(text) ? "" : " ";
      put(words.map((w) => ({ text: w.text, w })), size, `500 ${size}px ${SERIF}`, glue);
      if (tr[k]) {
        y += size * 0.1;
        const small = Math.round(size * 0.5);
        put(tr[k].split(/\s+/).map((t) => ({ text: t, w: null })), small, `italic 400 ${small}px ${SERIF}`, " ");
      }
      if (k < lines.length - 1) y += size * 0.35;
    });
    if (y <= height || size <= 24) return { placed, size, height: y };
  }
}

/** Text that fits: without what follows "(" or " - " in long titles, then
 *  cut with "…". */
function cut(g: CanvasRenderingContext2D, text: string, width: number) {
  if (g.measureText(text).width <= width) return text;
  const short = text.split(/ [-–(]/)[0].trim();
  let t = short || text;
  if (g.measureText(t).width <= width) return t;
  while (t && g.measureText(`${t}…`).width > width) t = t.slice(0, -1);
  return `${t.trimEnd()}…`;
}

/** 0–1, how much a kick is felt at `t`. */
function kickAt(p: Picture | null, t: number) {
  if (!p) return 0;
  let last = -Infinity;
  for (const [at, kinds] of p.drums) {
    if (at > t) break;
    if (kinds & KICK) last = at;
  }
  return Math.exp(-(t - last) / 0.16);
}

/** A painter for this card. What doesn't move is drawn only once. */
export function painter(c: Card): (g: CanvasRenderingContext2D, t: number | null) => void {
  const [W, H] = SIZES[c.shape];
  const story = c.shape === "story";
  const pad = 84;
  const back = document.createElement("canvas");
  [back.width, back.height] = [W, H];
  const b = back.getContext("2d")!;
  b.fillStyle = "#17090d";
  b.fillRect(0, 0, W, H);
  const square = c.cover ? Math.min(c.cover.naturalWidth, c.cover.naturalHeight) : 0;
  const coverAt = (g: CanvasRenderingContext2D, x: number, y: number, s: number) => {
    const i = c.cover!;
    g.drawImage(i, (i.naturalWidth - square) / 2, (i.naturalHeight - square) / 2, square, square, x, y, s, s);
  };
  if (c.cover) {
    // A soft blur: down to a few pixels and back up in steps.
    let small = document.createElement("canvas");
    small.width = small.height = 10;
    coverAt(small.getContext("2d")!, 0, 0, 10);
    for (const s of [40, 160, 640]) {
      const next = document.createElement("canvas");
      next.width = next.height = s;
      const n = next.getContext("2d")!;
      n.imageSmoothingQuality = "high";
      n.drawImage(small, 0, 0, s, s);
      small = next;
    }
    b.imageSmoothingQuality = "high";
    const s = Math.max(W, H) * 1.15;
    b.drawImage(small, (W - s) / 2, (H - s) / 2, s, s);
  }
  const shade = b.createLinearGradient(0, 0, 0, H);
  shade.addColorStop(0, "rgba(10,5,7,0.42)");
  shade.addColorStop(0.5, "rgba(10,5,7,0.62)");
  shade.addColorStop(1, "rgba(10,5,7,0.86)");
  b.fillStyle = shade;
  b.fillRect(0, 0, W, H);

  const art = story ? { s: 600, x: (W - 600) / 2, y: 210 } : { s: 250, x: pad, y: pad };
  const laneAt = story ? { y: 1500, h: 110 } : { y: 838, h: 80 };
  const textTop = story ? art.y + art.s + 90 : art.y + art.s + 56;
  const textHeight = laneAt.y - textTop - 56;
  const hasWords = c.words.length > 0;
  b.textBaseline = "alphabetic";
  const block = hasWords ? layOut(b, c.words, c.translation, W - pad * 2, textHeight, story ? 84 : 72, story) : null;
  const textY = block ? textTop + (textHeight - block.height) / 2 : 0;

  // The song: below the lane in a story, beside its cover in a square.
  b.fillStyle = "#fff";
  const by = c.track.artist ?? "";
  if (story || !hasWords) {
    const y = hasWords ? 1700 : story ? 1010 : 500;
    const big = hasWords ? 40 : 76;
    b.textAlign = "center";
    b.font = `600 ${big}px ${hasWords ? SANS : SERIF}`;
    b.fillText(cut(b, c.track.title, W - pad * 2), W / 2, y);
    b.fillStyle = "rgba(255,255,255,0.68)";
    b.font = `400 ${hasWords ? 32 : 40}px ${SANS}`;
    b.fillText(cut(b, by, W - pad * 2), W / 2, y + (hasWords ? 48 : 64));
  } else {
    const x = art.x + art.s + 40;
    b.textAlign = "left";
    b.font = `600 46px ${SANS}`;
    b.fillText(cut(b, c.track.title, W - x - pad), x, art.y + art.s / 2 - 4);
    b.fillStyle = "rgba(255,255,255,0.68)";
    b.font = `400 34px ${SANS}`;
    b.fillText(cut(b, by, W - x - pad), x, art.y + art.s / 2 + 46);
  }
  // Where it was made.
  const footY = story ? 1832 : 1000;
  b.font = `600 28px ${SANS}`;
  b.textAlign = "left";
  const name = "PalmSong";
  const wide = b.measureText(name).width + (c.logo ? 54 : 0);
  const footX = (W - wide) / 2;
  if (c.logo) b.drawImage(c.logo, footX, footY - 31, 42, 42);
  b.fillStyle = "rgba(255,255,255,0.72)";
  b.fillText(name, footX + (c.logo ? 54 : 0), footY);

  const notes = c.picture?.voice.filter((n) => n[0] < c.to && n[1] > c.from) ?? [];
  const kicks = c.picture?.drums.filter(([at, kinds]) => kinds & KICK && at >= c.from && at <= c.to) ?? [];
  const low = Math.min(...notes.map((n) => n[2])) - 1;
  const high = Math.max(...notes.map((n) => n[2])) + 1;
  const X = (t: number) => pad + ((t - c.from) / (c.to - c.from)) * (W - pad * 2);

  return (g, t) => {
    const still = t == null;
    const now = t ?? c.to;
    const hit = still ? 0.5 : kickAt(c.picture, now);
    g.drawImage(back, 0, 0);
    const mid = { x: art.x + art.s / 2, y: art.y + art.s / 2 };
    // The kick goes out from behind the cover.
    if (kicks.length || still) {
      for (let k = 0; k < 3; k++) {
        const r = art.s * (0.53 + k * 0.055 + hit * 0.03 * (k + 1));
        g.strokeStyle = `rgba(255,79,139,${(hit * (0.55 - k * 0.16)).toFixed(3)})`;
        g.lineWidth = art.s * 0.008;
        g.beginPath();
        g.roundRect(mid.x - r, mid.y - r, r * 2, r * 2, art.s * (0.07 + k * 0.05));
        g.stroke();
      }
    }
    const s = art.s * (still ? 1 : 1 + hit * 0.03);
    const at = { x: mid.x - s / 2, y: mid.y - s / 2 };
    g.save();
    g.shadowColor = "rgba(0,0,0,0.5)";
    g.shadowBlur = 60;
    g.shadowOffsetY = 24;
    g.fillStyle = "#2a1219";
    g.beginPath();
    g.roundRect(at.x, at.y, s, s, s * 0.045);
    g.fill();
    g.restore();
    g.save();
    g.beginPath();
    g.roundRect(at.x, at.y, s, s, s * 0.045);
    g.clip();
    if (c.cover) coverAt(g, at.x, at.y, s);
    else if (c.logo) g.drawImage(c.logo, at.x, at.y, s, s);
    g.restore();

    if (block) {
      g.textAlign = "left";
      g.textBaseline = "alphabetic";
      const x0 = story ? W / 2 : pad;
      for (const p of block.placed) {
        const small = p.w == null;
        g.font = small ? `italic 400 ${Math.round(block.size * 0.5)}px ${SERIF}` : `500 ${block.size}px ${SERIF}`;
        // Each word comes up as it's sung.
        const lit = small || still || p.w!.start < 0 ? 1 : Math.max(0, Math.min(1, (now - p.w!.start + 0.05) / 0.18));
        g.fillStyle = small ? "rgba(255,170,198,0.95)" : `rgba(255,255,255,${(0.3 + 0.7 * lit).toFixed(3)})`;
        g.fillText(p.text, x0 + p.x, textY + p.y);
      }
    }

    // The voice as it's felt, and the kicks under it.
    const done = X(now);
    const thick = laneAt.h * 0.1;
    for (const [start, end, pitch] of notes) {
      const a = Math.max(pad, X(start));
      const z = Math.min(W - pad, X(end) - 2);
      const y = laneAt.y + (1 - (pitch - low) / Math.max(1, high - low)) * (laneAt.h - thick);
      const on = !still && now >= start && now <= end;
      const bar = (to: number, colour: string, h: number) => {
        if (to <= a) return;
        g.fillStyle = colour;
        g.beginPath();
        g.roundRect(a, y + (thick - h) / 2, Math.max(h, to - a), h, h / 2);
        g.fill();
      };
      bar(z, "rgba(255,255,255,0.22)", thick);
      bar(Math.min(z, done), PINK, on ? thick * 1.5 : thick);
    }
    for (const [at] of kicks) {
      g.fillStyle = at <= now ? "rgba(255,255,255,0.9)" : "rgba(255,255,255,0.25)";
      const r = !still && at <= now ? 4 + 6 * Math.exp(-(now - at) / 0.2) : 4;
      g.beginPath();
      g.arc(X(at), laneAt.y + laneAt.h + 30, r, 0, Math.PI * 2);
      g.fill();
    }
  };
}

/** Linux says it can film whether or not the system has the parts for it, so it's tried. */
function films(type: string) {
  try {
    const rec = new MediaRecorder(document.createElement("canvas").captureStream(), { mimeType: type });
    rec.start();
    rec.stop();
    return true;
  } catch {
    return false;
  }
}

let made: string | null | undefined;

/** The kind of video this window can make, if any. */
export function videoType() {
  if (typeof MediaRecorder === "undefined" || !HTMLCanvasElement.prototype.captureStream) return null;
  const can = (t: string) => MediaRecorder.isTypeSupported(t) && (os !== "linux" || films(t));
  return (made ??= ["video/mp4", "video/webm"].find(can) ?? null);
}

/** Films the canvas while `draw` paints the clip on it once, in real time. */
export async function film(canvas: HTMLCanvasElement, type: string, seconds: number, draw: (at: number) => void, stopped: () => boolean, progress: (f: number) => void): Promise<Blob | null> {
  draw(0);
  const rec = new MediaRecorder(canvas.captureStream(30), { mimeType: type, videoBitsPerSecond: 12_000_000 });
  const parts: Blob[] = [];
  rec.ondataavailable = (e) => e.data.size && parts.push(e.data);
  const ended = new Promise<void>((done, fail) => {
    rec.onstop = () => done();
    rec.onerror = () => fail(new Error(tx("The video couldn't be made.")));
  });
  rec.start();
  const t0 = performance.now();
  let hid = false;
  await new Promise<void>((done) => {
    const step = () => {
      // Out of sight nothing is drawn, and the clip would stand still.
      hid ||= document.hidden;
      if (hid) return done();
      const at = (performance.now() - t0) / 1000;
      if (stopped() || at >= seconds) return done();
      draw(at);
      progress(at / seconds);
      requestAnimationFrame(step);
    };
    step();
  });
  rec.stop();
  await ended;
  if (hid) throw new Error(tx("Keep PalmSong's window open while the video is made."));
  return stopped() || !parts.length ? null : new Blob(parts, { type });
}
