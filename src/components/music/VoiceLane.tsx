import { useRef } from "react";
import { livePosition } from "../../lib/store";
import { MUSIC } from "../../lib/colours";
import type { Picture } from "../../lib/types";
import { useFrame } from "../../lib/frames";
import { AHEAD, drawBead, drawNotes, fit, rgba, type View } from "./draw";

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
