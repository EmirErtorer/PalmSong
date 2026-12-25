// Score: the song's parts scrolling past a "now" line, so what's coming can be seen. Notes sit at
// their pitch, each drum has its row, the bass is as tall as it's loud, beats and bars are a grid.
// The left side says what up and down mean. After Stephen Malinowski's Music Animation Machine,
// with the rhythm added.
import { useRef } from "react";
import { livePosition } from "../../lib/store";
import { MUSIC } from "../../lib/colours";
import type { Picture } from "../../lib/types";
import { useFrame } from "../../lib/frames";
import { AHEAD, DRUM_ROWS, drawBass, drawDrums, drawNotes, drawVoice, fit, lowerBound, noteAt, noteName, rgba, yOf } from "./draw";
import { rtl, tx, upper } from "../../i18n";

type Lane = readonly [number, number];
type Lanes = Record<"inst" | "voice" | "drums" | "bass", Lane>;

/** Where the names on the left start, and how wide they get before they're squeezed. */
const SIDE = 14;
const WIDEST = 110;
const sideFont = (size: number) => `600 ${size}px ${rtl ? "" : "ui-monospace, "}system-ui, monospace`;

let gutterWidth = 0;

/** The room on the left: for the longest name in the app's language, and a note's name beside it. */
function gutterFor(g: CanvasRenderingContext2D) {
  if (gutterWidth) return gutterWidth;
  const wide = (size: number, texts: string[]) => {
    g.font = sideFont(size);
    return Math.max(...texts.map((s) => g.measureText(upper(s)).width));
  };
  const names = wide(9, [tx("Instr."), tx("Voice"), tx("Bass")]);
  const notes = wide(10, ["C#4"]);
  const beside = Math.max(names, wide(8, [tx("↑ higher")])) + 8 + notes;
  const alone = Math.max(wide(9, DRUM_ROWS.map((d) => d.name)), wide(8, [tx("↕ louder")]));
  gutterWidth = Math.ceil(Math.max(82, SIDE + Math.min(WIDEST + 8 + notes, Math.max(beside, alone)) + 8));
  return gutterWidth;
}

/** The lanes' names, and what up and down are in them: high and low notes with the one that sounds
 *  now, a drum on each row, and loudness. */
function sides(g: CanvasRenderingContext2D, p: Picture, t: number, band: Lanes, gutter: number) {
  const col = MUSIC;
  g.textBaseline = "middle";
  const write = (text: string, y: number, color: string = col.text, size = 9) => {
    g.font = sideFont(size);
    g.fillStyle = color;
    g.fillText(upper(text), SIDE, y, WIDEST);
  };
  const named = (name: string, up: string, b: Lane) => {
    const mid = (b[0] + b[1]) / 2;
    write(name, mid - 6);
    write(up, mid + 6, rgba(col.drums, 0.45), 8);
  };
  const pitched = (name: string, notes: Picture["voice"], range: [number, number], b: Lane, color: string) => {
    named(name, tx("↑ higher"), b);
    const n = noteAt(notes, t);
    if (!n) return;
    // The note's name sits where the note is.
    const y = yOf(n[2], range, b);
    g.textAlign = "right";
    g.font = "600 10px ui-monospace, monospace";
    g.fillStyle = color;
    g.fillText(noteName(n[2]), gutter - 8, y);
    g.textAlign = "start";
  };
  if (p.has_notes) {
    pitched(tx("Instr."), p.instrument, p.instrument_range, band.inst, col.inst);
    pitched(tx("Voice"), p.voice, p.voice_range, band.voice, col.voice);
  }
  const row = (band.drums[1] - band.drums[0]) / DRUM_ROWS.length;
  DRUM_ROWS.forEach((d, i) => write(d.name, band.drums[0] + row * (i + 0.5)));
  named(tx("Bass"), tx("↕ louder"), band.bass);
}

/** `mini`: the small one in the player bar, without lane names or words. */
export function ScoreScene({ picture, mini = false }: { picture: Picture | null; mini?: boolean }) {
  const canvas = useRef<HTMLCanvasElement>(null);

  useFrame(() => {
    const c = canvas.current;
    if (!c || !c.clientWidth) return;
    const col = MUSIC;
    const { g, W, H } = fit(c);
    const p = picture;
    if (!p) return;
    const t = livePosition();
    // Lane names live in a gutter on the left; the song scrolls right of it.
    const k = mini ? 0.5 : 1;
    const gutter = mini ? 0 : gutterFor(g);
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
      inst: [top + 5, top + h * 0.17],
      voice: [top + h * 0.22, top + h * 0.5],
      drums: [top + h * 0.56, top + h * 0.81],
      bass: [top + h * 0.86, bottom],
    } as const;
    if (!mini) sides(g, p, t, band, gutter);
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

    const v = { g, X, t, t0, t1, k };
    if (p.has_notes) {
      drawNotes(v, p.instrument, p.instrument_range, band.inst, col.inst);
      drawVoice(v, p.voice, p.voice_range, band.voice, col.voice);
    } else if (!mini) {
      g.fillStyle = col.text;
      g.font = "13px var(--font), system-ui";
      g.textAlign = "center";
      g.fillText(tx("Prepare this song to see its melody here"), (nowX + W) / 2, (band.inst[0] + band.voice[1]) / 2);
      g.textAlign = "start";
    }

    drawDrums(v, p.drums, band.drums, col.drums);
    drawBass(v, p.bass, band.bass, col.bass);

    g.restore();
    // Now.
    g.fillStyle = rgba(col.drums, 0.55);
    g.fillRect(nowX - 0.5, top - (mini ? 0 : 6), 1, h + (mini ? 0 : 6));
  });

  return (
    <div className="music-scene">
      <canvas ref={canvas} />
      {!picture && !mini && <div className="music-scene-msg muted">{tx("Play a song from your library to see its parts.")}</div>}
    </div>
  );
}
