// The end of a song: the grade, what the hits were like, and where it went well.
import { motion } from "motion/react";
import { useMemo } from "react";
import { difficultyName, partsName, type Chart, type Hit, type Judgment, type Over } from "../../lib/game";
import { useStore } from "../../lib/store";
import type { Track } from "../../lib/types";
import { Cover, Key } from "../Controls";
import { num, percent, tx, txc } from "../../i18n";

const KINDS: { id: Judgment; label: string }[] = [
  { id: "perfect", label: tx("Perfect") },
  { id: "great", label: tx("Great") },
  { id: "good", label: tx("Good") },
  { id: "miss", label: tx("Missed") },
];
const WORTH: Record<Judgment, number> = { perfect: 1, great: 0.8, good: 0.5, miss: 0 };
const BARS = 72;

const SAY: Record<string, string> = {
  S: tx("Nearly every note, right on time."),
  A: tx("Brilliant!"),
  B: tx("Nice work."),
  C: tx("Good start. Try again."),
  D: tx("Try an easier or slower setting."),
};

/** How well it went over the song, in equal parts of time. */
function Course({ chart, hits }: { chart: Chart; hits: Hit[] }) {
  const bars = useMemo(() => {
    const sum = Array.from({ length: BARS }, () => ({ n: 0, worth: 0 }));
    for (const h of hits) {
      const at = (chart.notes[h.index].time - chart.start) / Math.max(1, chart.duration - chart.start);
      const b = sum[Math.min(BARS - 1, Math.max(0, Math.floor(at * BARS)))];
      b.n++;
      b.worth += WORTH[h.judgment];
    }
    return sum;
  }, [chart, hits]);
  return (
    <div className="course" role="img" aria-label={tx("How well it went over the song")}>
      {bars.map((b, i) => (
        <span key={i} className={b.n ? (b.worth / b.n >= 0.75 ? "good" : "") : "none"} style={{ height: b.n ? `${12 + (88 * b.worth) / b.n}%` : undefined }} />
      ))}
    </div>
  );
}

export function ResultsPage(props: { over: Over; track: Track; chart: Chart; hits: Hit[]; onAgain: () => void; onBack: () => void }) {
  const { over, track, chart, hits, onAgain, onBack } = props;
  const { results, best, newBest } = over;
  const s = results.score;
  const timing = useStore((st) => Math.round(st.settings?.game.timingMs ?? 0));
  return (
    <div className="results">
      <div className="results-grade">
        <motion.div className="results-letter" initial={{ scale: 1.5, opacity: 0 }} animate={{ scale: 1, opacity: 1 }} transition={{ type: "spring", stiffness: 260, damping: 18 }}>
          {results.grade}
        </motion.div>
        <div className="results-say">{SAY[results.grade]}</div>
      </div>
      <div className="results-body">
        <div className="row" style={{ gap: 16 }}>
          <Cover path={track.cover} size={64} />
          <div style={{ minWidth: 0 }}>
            <h1 dir="auto" className="ellipsis">{track.title}</h1>
            <div className="muted">
              {[track.artist, partsName(chart.parts), difficultyName(results.difficulty)].filter(Boolean).join(" · ")}
            </div>
          </div>
        </div>
        <div className="results-numbers">
          {[
            [num(s.score), newBest ? tx("Score, a new best") : best && best.score > s.score ? tx("Score, best {best}", { best: num(best.score) }) : txc("points", "Score")],
            [percent(s.accuracy, 1), tx("Accuracy")],
            [String(s.max_combo), tx("Longest streak")],
          ].map(([v, label], i) => (
            <div key={label}>
              <div className="stage-number tabular">{v}</div>
              <div className={`stage-label ${i === 0 && newBest ? "hot-text" : ""}`}>{label}</div>
            </div>
          ))}
        </div>
        <div className="results-kinds">
          {KINDS.map((k) => (
            <div key={k.id} className={k.id}>
              <span>{k.label}</span>
              <div className="bar">
                <motion.div initial={{ scaleX: 0 }} animate={{ scaleX: s[k.id] / Math.max(1, results.notes) }} transition={{ duration: 0.5, delay: 0.1 }} />
              </div>
              <span className="tabular">{s[k.id]}</span>
            </div>
          ))}
        </div>
        <div>
          <Course chart={chart} hits={hits} />
          <div className="course-ends stage-label">
            <span>{txc("beginning of the song", "Start")}</span>
            <span>{tx("How it went over the song")}</span>
            <span>{txc("end of the song", "End")}</span>
          </div>
        </div>
        {Math.abs(timing) >= 15 && (
          <div className="faint">{timing > 0
            ? tx("Your presses usually come {ms} ms late with this sound output. PalmSong already counts that in.", { ms: timing })
            : tx("Your presses usually come {ms} ms early with this sound output. PalmSong already counts that in.", { ms: -timing })}</div>
        )}
        <div className="row">
          <button className="btn primary" autoFocus onClick={onAgain}>
            <Key>✕</Key>{" "}{tx("Play again")}</button>
          <button className="btn" onClick={onBack}>
            <Key>○</Key>{" "}{tx("Another song")}</button>
        </div>
      </div>
    </div>
  );
}
