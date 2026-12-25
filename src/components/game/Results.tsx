// The end of a song: the grade, what the hits were like, and where it went well.
import { motion } from "motion/react";
import { useMemo } from "react";
import { difficultyName, partsName, type Chart, type Hit, type Judgment, type Over } from "../../lib/game";
import { useStore } from "../../lib/store";
import type { Track } from "../../lib/types";
import { Cover, Key } from "../Controls";

const KINDS: { id: Judgment; label: string }[] = [
  { id: "perfect", label: "Perfect" },
  { id: "great", label: "Great" },
  { id: "good", label: "Good" },
  { id: "miss", label: "Missed" },
];
const WORTH: Record<Judgment, number> = { perfect: 1, great: 0.8, good: 0.5, miss: 0 };
const BARS = 72;

const SAY: Record<string, string> = {
  S: "Nearly every note, right on time.",
  A: "You had this song in your hands.",
  B: "Most of it was there.",
  C: "A good start. It gets easier the second time.",
  D: "Try it one step easier, or slower to warm up.",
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
    <div className="course" role="img" aria-label="How well it went over the song">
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
          <Cover path={track.cover} size={64} radius={8} />
          <div style={{ minWidth: 0 }}>
            <h1 className="ellipsis">{track.title}</h1>
            <div className="muted">
              {[track.artist, partsName(chart.parts), difficultyName(results.difficulty)].filter(Boolean).join(" · ")}
            </div>
          </div>
        </div>
        <div className="results-numbers">
          {[
            [s.score.toLocaleString("en-US"), newBest ? "Score, a new best" : best && best.score > s.score ? `Score, best ${best.score.toLocaleString("en-US")}` : "Score"],
            [`${(s.accuracy * 100).toFixed(1)}%`, "Accuracy"],
            [String(s.max_combo), "Longest streak"],
          ].map(([v, label]) => (
            <div key={label}>
              <div className="stage-number tabular">{v}</div>
              <div className={`stage-label ${label.endsWith("new best") ? "hot-text" : ""}`}>{label}</div>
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
            <span>Start</span>
            <span>How it went over the song</span>
            <span>End</span>
          </div>
        </div>
        {Math.abs(timing) >= 15 && (
          <div className="faint">
            Your presses usually come {Math.abs(timing)} ms {timing > 0 ? "late" : "early"} with this sound output. PalmSong already counts that in.
          </div>
        )}
        <div className="row">
          <button className="btn primary" autoFocus onClick={onAgain}>
            <Key>✕</Key> Play again
          </button>
          <button className="btn" onClick={onBack}>
            <Key>○</Key> Another song
          </button>
        </div>
      </div>
    </div>
  );
}
