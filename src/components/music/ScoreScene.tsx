// Score: the song's parts scrolling past a "now" line, so what's coming can be seen. Notes sit at
// their pitch, drum hits by kind, the bass as a river, beats and bars as a grid. After Stephen
// Malinowski's Music Animation Machine, with the rhythm added.
import { useRef } from "react";
import { livePosition } from "../../lib/store";
import { MUSIC } from "../../lib/colours";
import type { Picture } from "../../lib/types";
import { useFrame } from "../../lib/frames";
import { AHEAD, BEAT, drawBead, drawNotes, fit, HAT, KICK, lowerBound, rgba, SNARE } from "./draw";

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
