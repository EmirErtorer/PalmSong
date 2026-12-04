// Play-along mode: pick a song and difficulty, play on the highway, see
// results. Judging happens in the engine; this view only renders.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useRef, useState } from "react";
import { fmtTime } from "../lib/api";
import { useStore } from "../lib/store";
import type { Track } from "../lib/types";
import { Cover, clickable, listKeys } from "../components/Controls";
import { Highway, LANE_LABELS, type HighwayHandle, type HwNote } from "../components/Highway";
import { onBluetooth } from "../components/LinkStatus";
import { IconGame, IconPause, IconPlay, IconX } from "../components/Icons";

type Difficulty = "easy" | "medium" | "hard" | "expert";
const DIFFS: { id: Difficulty; label: string; desc: string }[] = [
  { id: "easy", label: "Easy", desc: "Kicks and snares on the beat" },
  { id: "medium", label: "Medium", desc: "Eighth notes, a few holds" },
  { id: "hard", label: "Hard", desc: "Hats, chords, faster runs" },
  { id: "expert", label: "Expert", desc: "Everything the song has" },
];

interface Score {
  score: number;
  combo: number;
  max_combo: number;
  perfect: number;
  good: number;
  miss: number;
  multiplier: number;
  accuracy: number;
}
interface Best {
  score: number;
  accuracy: number;
  grade: string;
  maxCombo: number;
}
interface Results {
  score: Score;
  grade: string;
  difficulty: Difficulty;
  title: string;
  trackId: string;
  notes: number;
  completed: boolean;
}

type GameEv =
  | { type: "preparing"; progress: number }
  | { type: "chart"; notes: HwNote[]; difficulty: Difficulty; tempo: number; duration: number; title: string; start: number }
  | { type: "state"; time: number; playing: boolean; score: Score }
  | { type: "judgment"; hit: { index: number; lane: number; judgment: "perfect" | "good" | "miss"; error_ms: number | null }; score: Score }
  | { type: "press"; lane: number; down: boolean }
  | { type: "error"; message: string }
  | { type: "calibTap"; count: number; needed: number; error_ms: number }
  | { type: "calibDone"; mode: string; offset_ms: number; spread_ms: number; taps: number };

/** Tap-along calibration (required before the first game). */
export function GameCalibration({ compact = false }: { compact?: boolean }) {
  const g = useStore((s) => s.settings?.game);
  const [running, setRunning] = useState<null | "audio" | "feel">(null);
  const [taps, setTaps] = useState<{ count: number; needed: number; last: number } | null>(null);
  const [result, setResult] = useState<string | null>(null);
  const [feelDone, setFeelDone] = useState(false);
  const connected = useStore((s) => !!s.device?.connected);
  useEffect(() => {
    const un = listen<GameEv>("game", (e) => {
      const ev = e.payload;
      if (ev.type === "calibTap") setTaps({ count: ev.count, needed: ev.needed, last: ev.error_ms });
      if (ev.type === "calibDone") {
        if (ev.mode === "feel") setFeelDone(true);
        setRunning(null);
        setTaps(null);
        setResult(`${ev.mode === "feel" ? "Feel" : "Sound"} offset ${ev.offset_ms > 0 ? "+" : ""}${Math.round(ev.offset_ms)} ms (spread ±${Math.round(ev.spread_ms / 2)} ms)`);
      }
    });
    return () => {
      un.then((f) => f());
    };
  }, []);
  const start = (mode: "audio" | "feel") => {
    setResult(null);
    setTaps({ count: 0, needed: 16, last: 0 });
    setRunning(mode);
    invoke("calib_tap_start", { mode });
  };
  const stop = () => {
    invoke("calib_tap_stop");
    setRunning(null);
    setTaps(null);
  };
  if (!g) return null;
  return (
    <div className="card">
      <div className="card-head">
        <h3>Game timing</h3>
        {g.calibrated ? <span className="badge ok">Calibrated</span> : <span className="badge bad">Required before playing</span>}
      </div>
      <div className="col" style={{ gap: 12 }}>
        {!compact && (
          <div className="muted" style={{ lineHeight: 1.5 }}>
            Tap any face button or trigger in time with the clicks: 3 warm-up taps, then 16 counted. First tap to what you
            <b> feel</b> (music muted), then to what you <b>hear</b> (haptics muted).
          </div>
        )}
        <div className="row">
          <button className={`btn ${feelDone ? "" : "primary"}`} disabled={!!running || !connected} onClick={() => start("feel")}>
            1 · Tap to what you feel
          </button>
          <button className={`btn ${feelDone ? "primary" : ""}`} disabled={!!running || !connected} onClick={() => start("audio")}>
            2 · Tap to what you hear
          </button>
          {!connected && <span className="faint" style={{ fontSize: 12 }}>Connect the controller: you tap its buttons.</span>}
          {running && (
            <button className="btn" onClick={stop}>
              Stop
            </button>
          )}
        </div>
        {taps && (
          <div className="row" style={{ gap: 6, flexWrap: "wrap" }}>
            {Array.from({ length: taps.needed }, (_, i) => (
              <motion.span
                key={i}
                className="dot"
                animate={{ scale: i < taps.count ? 1.3 : 1 }}
                style={{ background: i < taps.count ? "var(--accent)" : undefined }}
              />
            ))}
            <span className="faint tabular" style={{ marginLeft: 8 }}>
              {taps.count > 0 ? `last ${taps.last > 0 ? "+" : ""}${Math.round(taps.last)} ms` : running === "feel" ? "Tap with the pulses…" : "Tap with the clicks…"}
            </span>
          </div>
        )}
        {result && <div className="hot-text" style={{ fontWeight: 650 }}>{result}</div>}
        <div className="faint tabular" style={{ fontSize: 12 }}>
          Input offset {Math.round(g.inputOffsetMs)} ms · audio offset {Math.round(g.audioOffsetMs)} ms · windows Perfect ±{g.perfectMs} ms, Good ±{g.goodMs} ms
        </div>
      </div>
    </div>
  );
}

function SongPicker({ onStart }: { onStart: (t: Track, d: Difficulty) => void }) {
  const library = useStore((s) => s.library);
  const calibrated = useStore((s) => s.settings?.game.calibrated ?? false);
  const bluetooth = useStore((s) => onBluetooth(s.device));
  const tracks = useMemo(() => library.filter((t) => !t.error), [library]);
  const [sel, setSel] = useState<Track | null>(tracks[0] ?? null);
  const [diff, setDiff] = useState<Difficulty>("medium");
  const [bests, setBests] = useState<Record<string, Best>>({});
  const [q, setQ] = useState("");
  useEffect(() => {
    if (sel) invoke<Record<string, Best>>("game_scores", { trackId: sel.id }).then(setBests);
  }, [sel]);
  const list = tracks.filter((t) => `${t.title} ${t.artist ?? ""}`.toLowerCase().includes(q.toLowerCase()));
  return (
    <div className="col" style={{ gap: 16 }}>
      <div className="row" style={{ justifyContent: "space-between", alignItems: "flex-end" }}>
        <div>
          <h1>
            <span className="hot-text">Play along</span>
          </h1>
          <div className="muted" style={{ marginTop: 4 }}>
            Kicks on L2 / R2, everything else on the face buttons. Feel every hit.
          </div>
        </div>
        <input className="search" placeholder="Search songs" value={q} onChange={(e) => setQ(e.target.value)} />
      </div>
      {bluetooth && (
        <div className="notice">
          Over Bluetooth you feel your own hits about 0.1 seconds late. Plug in the cable for Play along.
        </div>
      )}
      {!calibrated && <GameCalibration compact />}
      <div style={{ display: "grid", gridTemplateColumns: "minmax(0,1fr) 340px", gap: 18 }}>
        <div className="card" style={{ padding: 8, height: "calc(100vh - 260px)", minHeight: 370, overflow: "auto" }} onKeyDown={listKeys}>
          {list.length === 0 && <div className="faint" style={{ padding: 16 }}>Add songs in the Library first.</div>}
          {list.map((t) => (
            <div key={t.id} data-id={t.id} className={`queue-item ${sel?.id === t.id ? "current" : ""}`} {...clickable(() => setSel(t))} aria-current={sel?.id === t.id} onDoubleClick={() => calibrated && onStart(t, diff)}>
              <Cover path={t.cover} size={36} radius={7} />
              <div style={{ minWidth: 0, flex: 1 }}>
                <div className="ellipsis" style={{ fontWeight: 560 }}>
                  {t.title}
                </div>
                <div className="ellipsis faint" style={{ fontSize: 12 }}>
                  {t.artist ?? "–"}
                </div>
              </div>
              <span className="faint tabular">{fmtTime(t.duration)}</span>
            </div>
          ))}
        </div>
        <div className="col" style={{ gap: 12 }}>
          {sel && (
            <div className="card row" style={{ gap: 14 }}>
              <Cover path={sel.cover} size={64} radius={12} />
              <div style={{ minWidth: 0 }}>
                <div className="ellipsis" style={{ fontWeight: 650, fontSize: 15 }}>
                  {sel.title}
                </div>
                <div className="ellipsis muted">{sel.artist ?? "–"}</div>
              </div>
            </div>
          )}
          {DIFFS.map((d) => (
            <button key={d.id} className={`preset ${diff === d.id ? "on" : ""}`} onClick={() => setDiff(d.id)} style={{ display: "flex", alignItems: "center", gap: 12 }}>
              {diff === d.id && <motion.div layoutId="diff-ring" className="preset-ring" transition={{ type: "spring", stiffness: 500, damping: 38 }} />}
              <div style={{ flex: 1 }}>
                <div className="preset-name">{d.label}</div>
                <div className="preset-desc">{d.desc}</div>
              </div>
              {bests[d.id] && (
                <div style={{ textAlign: "right" }}>
                  <div className="hot-text" style={{ fontWeight: 800, fontSize: 18 }}>
                    {bests[d.id].grade}
                  </div>
                  <div className="faint tabular" style={{ fontSize: 11 }}>
                    {bests[d.id].score.toLocaleString()}
                  </div>
                </div>
              )}
            </button>
          ))}
          <button className="btn primary" style={{ height: 44, justifyContent: "center", fontSize: 15 }} disabled={!sel || !calibrated} onClick={() => sel && onStart(sel, diff)}>
            <IconGame /> {calibrated ? "Start" : "Do the two tap tests above first"}
          </button>
        </div>
      </div>
    </div>
  );
}

function ResultsCard({ r, best, newBest, onRetry, onBack }: { r: Results; best: Best | null; newBest: boolean; onRetry: () => void; onBack: () => void }) {
  const s = r.score;
  return (
    <motion.div className="card" initial={{ opacity: 0, scale: 0.96, y: 12 }} animate={{ opacity: 1, scale: 1, y: 0 }} transition={{ type: "spring", stiffness: 320, damping: 26 }} style={{ maxWidth: 560, margin: "40px auto", padding: 30, textAlign: "center" }}>
      <div className="faint" style={{ textTransform: "uppercase", letterSpacing: "0.1em", fontSize: 11, fontWeight: 700 }}>
        {r.completed ? "Song complete" : "Stopped"} · {r.difficulty}
      </div>
      <h2 style={{ marginTop: 6 }}>{r.title}</h2>
      <motion.div initial={{ scale: 0.4, opacity: 0 }} animate={{ scale: 1, opacity: 1 }} transition={{ delay: 0.15, type: "spring", stiffness: 260, damping: 14 }} className="hot-text" style={{ fontSize: 96, fontWeight: 900, lineHeight: 1.1, fontFamily: "var(--font-display)" }}>
        {r.grade}
      </motion.div>
      <div className="tabular" style={{ fontSize: 28, fontWeight: 700 }}>
        {s.score.toLocaleString()}
      </div>
      {newBest && <div className="badge hot" style={{ marginTop: 8 }}>New best!</div>}
      <div className="row" style={{ justifyContent: "center", gap: 26, marginTop: 20 }}>
        {[
          ["Accuracy", `${(s.accuracy * 100).toFixed(1)}%`],
          ["Perfect", s.perfect],
          ["Good", s.good],
          ["Miss", s.miss],
          ["Max combo", s.max_combo],
        ].map(([k, v]) => (
          <div key={k} className="readout">
            <div className="readout-value">{v}</div>
            <div className="readout-label">{k}</div>
          </div>
        ))}
      </div>
      {best && !newBest && (
        <div className="faint" style={{ marginTop: 14 }}>
          Best: {best.grade} · {best.score.toLocaleString()}
        </div>
      )}
      <div className="row" style={{ justifyContent: "center", marginTop: 22 }}>
        <button className="btn primary" onClick={onRetry}>
          Play again
        </button>
        <button className="btn" onClick={onBack}>
          Choose another song
        </button>
      </div>
    </motion.div>
  );
}

export function GameView() {
  const [phase, setPhase] = useState<"select" | "loading" | "playing" | "results">("select");
  const [chart, setChart] = useState<{ notes: HwNote[]; title: string; duration: number; start: number } | null>(null);
  const [score, setScore] = useState<Score | null>(null);
  const [progress, setProgress] = useState(0);
  const [time, setTime] = useState(0);
  const [paused, setPaused] = useState(false);
  const [over, setOver] = useState<{ results: Results; best: Best | null; newBest: boolean } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const last = useRef<{ track: Track; diff: Difficulty } | null>(null);
  const hw = useRef<HighwayHandle | null>(null);
  const speed = useStore((s) => s.settings?.game.scrollSpeed ?? 1);
  const phaseRef = useRef(phase);
  phaseRef.current = phase;

  useEffect(() => {
    const unGame = listen<GameEv>("game", (e) => {
      const ev = e.payload;
      switch (ev.type) {
        case "preparing":
          setProgress(ev.progress);
          break;
        case "chart":
          setChart({ notes: ev.notes, title: ev.title, duration: ev.duration, start: ev.start });
          setScore(null);
          setPhase("playing");
          break;
        case "state":
          hw.current?.setTime(ev.time, ev.playing);
          setScore(ev.score);
          setTime(ev.time);
          break;
        case "judgment":
          hw.current?.judge(ev.hit.index, ev.hit.lane, ev.hit.judgment);
          setScore(ev.score);
          break;
        case "press":
          hw.current?.press(ev.lane, ev.down);
          break;
        case "error":
          setError(ev.message);
          setPhase("select");
          break;
      }
    });
    const unOver = listen<{ results: Results; best: Best | null; newBest: boolean }>("game-over", (e) => {
      setOver(e.payload);
      setPhase("results");
    });
    const onKey = (e: KeyboardEvent) => {
      if (phaseRef.current === "playing" && (e.key === "Escape" || e.code === "Space")) {
        e.preventDefault();
        setPaused((p) => {
          invoke("game_pause", { paused: !p });
          return !p;
        });
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      unGame.then((f) => f());
      unOver.then((f) => f());
      window.removeEventListener("keydown", onKey);
      if (phaseRef.current === "playing" || phaseRef.current === "loading") invoke("game_stop");
    };
  }, []);

  const start = (track: Track, diff: Difficulty) => {
    last.current = { track, diff };
    setError(null);
    setOver(null);
    setPaused(false);
    setProgress(0);
    setPhase("loading");
    invoke("game_start", { trackId: track.id, difficulty: diff }).catch((e) => {
      setError(String(e));
      setPhase("select");
    });
  };

  if (phase === "select")
    return (
      <>
        {error && <div className="card err-text" style={{ marginBottom: 12 }}>{error}</div>}
        <SongPicker onStart={start} />
      </>
    );
  if (phase === "results" && over)
    return <ResultsCard r={over.results} best={over.best} newBest={over.newBest} onRetry={() => last.current && start(last.current.track, last.current.diff)} onBack={() => setPhase("select")} />;
  if (phase === "loading" || !chart)
    return (
      <div className="col" style={{ alignItems: "center", justifyContent: "center", height: "60vh", gap: 12 }}>
        <h2>Preparing chart…</h2>
        <div className="faint">{progress > 0 ? `Analysing ${Math.round(progress * 100)}%` : "Reading the song"}</div>
      </div>
    );

  const s = score;
  const countdown = time < chart.start ? Math.ceil(chart.start - time) : 0;
  return (
    <div style={{ position: "absolute", inset: "0 0 0 0", display: "flex", flexDirection: "column" }}>
      <div className="row" style={{ padding: "0 32px 10px", justifyContent: "space-between" }}>
        <div className="row" style={{ gap: 26 }}>
          <div className="readout">
            <div className="readout-value">{(s?.score ?? 0).toLocaleString()}</div>
            <div className="readout-label">Score</div>
          </div>
          <div className="readout">
            <div className="readout-value">{((s?.accuracy ?? 1) * 100).toFixed(1)}%</div>
            <div className="readout-label">Accuracy</div>
          </div>
          <div className="readout">
            <div className="readout-value">×{s?.multiplier ?? 1}</div>
            <div className="readout-label">Multiplier</div>
          </div>
        </div>
        <div className="muted ellipsis" style={{ maxWidth: 360, fontWeight: 600 }}>
          {chart.title}
        </div>
        <div className="row">
          <button
            className="btn"
            onClick={() =>
              setPaused((p) => {
                invoke("game_pause", { paused: !p });
                return !p;
              })
            }
          >
            {paused ? <IconPlay /> : <IconPause />} {paused ? "Resume" : "Pause"}
          </button>
          <button className="btn" onClick={() => invoke("game_stop").then(() => setPhase("select"))}>
            <IconX /> Quit
          </button>
        </div>
      </div>
      <div style={{ padding: "0 32px" }}>
        <div className="seek-rail" style={{ position: "relative", top: 0 }}>
          <div className="seek-fill" style={{ width: `${Math.max(0, Math.min(1, (time - chart.start) / Math.max(1, chart.duration - chart.start))) * 100}%`, background: "var(--hot)" }} />
        </div>
      </div>
      <div style={{ position: "relative", flex: 1 }}>
        <Highway notes={chart.notes} speed={speed} handleRef={hw} />
        <AnimatePresence>
          {(s?.combo ?? 0) >= 5 && (
            <motion.div
              key={Math.floor((s?.combo ?? 0) / 10)}
              initial={{ scale: 1.4, opacity: 0 }}
              animate={{ scale: 1, opacity: 1 }}
              exit={{ opacity: 0 }}
              style={{ position: "absolute", top: 18, left: 0, right: 0, textAlign: "center", pointerEvents: "none" }}
            >
              <div className="hot-text tabular" style={{ fontSize: 44, fontWeight: 900 }}>
                {s?.combo}
              </div>
              <div className="readout-label">combo</div>
            </motion.div>
          )}
        </AnimatePresence>
        {countdown > 0 && (
          <motion.div key={countdown} initial={{ scale: 1.6, opacity: 0 }} animate={{ scale: 1, opacity: 1 }} style={{ position: "absolute", inset: 0, display: "grid", placeItems: "center", pointerEvents: "none" }}>
            <div className="hot-text" style={{ fontSize: 120, fontWeight: 900 }}>
              {countdown}
            </div>
          </motion.div>
        )}
        {paused && (
          <div style={{ position: "absolute", inset: 0, display: "grid", placeItems: "center", background: "rgba(0,0,0,0.35)", backdropFilter: "blur(6px)" }}>
            <div className="col" style={{ alignItems: "center" }}>
              <h1>Paused</h1>
              <div className="muted">Space or Esc to resume</div>
            </div>
          </div>
        )}
        <div className="faint" style={{ position: "absolute", bottom: 8, left: 32, fontSize: 11 }}>
          Lanes: {LANE_LABELS.join("  ")}
        </div>
      </div>
    </div>
  );
}
