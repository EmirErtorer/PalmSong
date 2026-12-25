// The screen while a game runs: the road with the notes, and around it the
// song, the score and the streak.
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, type RefObject } from "react";
import { fmtTime } from "../../lib/api";
import { difficultyName, partsName, type Chart, type Score } from "../../lib/game";
import { useStore } from "../../lib/store";
import type { Track } from "../../lib/types";
import { Cover, Key } from "../Controls";
import { IconPause } from "../Icons";
import { useLooks } from "./buttons";
import { Highway } from "./highway";
import { num, tx, txc } from "../../i18n";
import { rich } from "../../i18n/rich";

export interface Paused {
  noController: boolean;
}

export function Stage(props: {
  chart: Chart;
  track: Track;
  score: Score | null;
  paused: Paused | null;
  onPause: (paused: boolean) => void;
  onAgain: () => void;
  onQuit: () => void;
  /** Where the running highway is put, for the engine's events. */
  highway: RefObject<Highway | null>;
}) {
  const { chart, track, score, paused, onPause, onAgain, onQuit, highway } = props;
  const speed = useStore((s) => s.settings?.game.scrollSpeed ?? 1);
  const canvas = useRef<HTMLCanvasElement>(null);
  const fill = useRef<HTMLDivElement>(null);
  const looks = useLooks();
  const looksNow = useRef(looks);
  looksNow.current = looks;
  const clock = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const total = Math.max(1, chart.duration - chart.start);
    const h = new Highway(canvas.current!, chart, speed, (now) => {
      const at = Math.min(total, Math.max(0, now - chart.start));
      if (fill.current) fill.current.style.transform = `scaleX(${at / total})`;
      const left = fmtTime(total - at);
      if (clock.current && clock.current.textContent !== left) clock.current.textContent = left;
    });
    h.setLooks(looksNow.current);
    highway.current = h;
    return () => {
      h.destroy();
      highway.current = null;
    };
  }, [chart, speed, highway]);

  useEffect(() => highway.current?.setLooks(looks), [looks, highway]);

  const combo = score?.combo ?? 0;
  const times = score?.multiplier ?? 1;
  return (
    <div className="game-stage">
      <canvas ref={canvas} />
      <div className="stage-progress">
        <div ref={fill} />
      </div>

      <div className="stage-side">
        <Cover path={track.cover} size={120} />
        <div className="stage-title">{track.title}</div>
        <div className="muted">{track.artist ?? ""}</div>
        <div className="stage-label">
          {partsName(chart.parts)} · {difficultyName(chart.difficulty)} · {rich("<clock></clock> left", { clock: () => <span ref={clock} /> })}</div>
      </div>

      <div className="stage-side right">
        <div className="stage-number tabular">{num(score?.score ?? 0)}</div>
        <div className="stage-label">{txc("points", "Score")}</div>
        <motion.div key={times} className={`stage-times ${times === 4 ? "full" : ""}`} initial={{ scale: times > 1 ? 1.35 : 1 }} animate={{ scale: 1 }} transition={{ type: "spring", stiffness: 420, damping: 20 }}>
          ×{times}
        </motion.div>
        <div className="stage-dots" aria-hidden>
          {Array.from({ length: 10 }, (_, i) => (
            <span key={i} className={times === 4 || i < combo % 10 ? "on" : ""} />
          ))}
        </div>
        <div className="stage-label">{times === 4 ? tx("The most you can get") : tx("{n} in a row to ×{times}", { n: 10 - (combo % 10), times: times + 1 })}</div>
      </div>

      <button className="stage-pause icon-btn" onClick={() => onPause(true)} title={tx("Pause (Space, or Options on the controller)")}>
        <IconPause />
      </button>

      <AnimatePresence>
        {paused && (
          <motion.div className="stage-paused" initial={{ opacity: 0 }} animate={{ opacity: 1 }} exit={{ opacity: 0 }} transition={{ duration: 0.12 }}>
            <div className="stage-sheet" role="dialog" aria-label={tx("Paused")}>
              <h1>{paused.noController ? tx("Controller disconnected") : tx("Paused")}</h1>
              <div className="muted">
                {paused.noController ? tx("Reconnect to continue.") : tx("The song goes back 2 seconds when you continue.")}
              </div>
              <button className="btn primary" autoFocus onClick={() => onPause(false)}>
                <Key>✕</Key>{" "}{tx("Continue")}</button>
              <button className="btn" onClick={onAgain}>{tx("Start over")}</button>
              <button className="btn" onClick={onQuit}>
                <Key>○</Key>{" "}{tx("Quit")}</button>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  );
}
