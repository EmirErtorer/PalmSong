// Play along: pick a song and how hard, play it on the controller, see how it
// went. The engine makes the notes and judges; this only shows it. A game
// covers the whole window.
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { api, fmtTime, on } from "../lib/api";
import { DIFFICULTIES, type Best, type Chart, type Difficulty, type Hit, type Over, type Score } from "../lib/game";
import { getState, setState, useStore } from "../lib/store";
import type { Pad, Track } from "../lib/types";
import { Cover, Key, clickable, listKeys } from "../components/Controls";
import { IconCheck, IconGame } from "../components/Icons";
import { onBluetooth } from "../components/LinkStatus";
import { useSongSearch } from "../lib/search";
import { keyName, useBindings } from "../components/game/buttons";
import { LaneBindings, choosing } from "../components/game/Bindings";
import type { Highway } from "../components/game/highway";
import { ResultsPage } from "../components/game/Results";
import { Stage, type Paused } from "../components/game/Stage";
import { ModelSetup, ProgressBar, STAGE } from "./SongControls";

interface Choice {
  track: Track;
  difficulty: Difficulty;
}

type Phase = { is: "pick" } | { is: "preparing" } | { is: "playing"; chart: Chart } | { is: "over"; chart: Chart; over: Over };

/** Calls `f` with the buttons of the controller while it's shown. */
function usePad(f: (b: Pad) => void) {
  const ref = useRef(f);
  ref.current = f;
  useEffect(() => {
    const un = on.pad((b) => ref.current(b));
    return () => {
      un.then((x) => x());
    };
  }, []);
}

function Picker({ choice, setChoice, onStart }: { choice: Choice | null; setChoice: (c: Choice) => void; onStart: () => void }) {
  const library = useStore((s) => s.library);
  const prepared = useStore((s) => s.prepared);
  const model = useStore((s) => s.model);
  const connected = useStore((s) => !!s.device?.connected);
  const bluetooth = useStore((s) => onBluetooth(s.device));
  const remote = useStore((s) => !!s.settings?.controllerRemote);
  const [q, setQ] = useState("");
  const [bests, setBests] = useState<Partial<Record<Difficulty, Best>>>({});
  const playable = useMemo(() => library.filter((t) => !t.error), [library]);
  const list = useSongSearch(playable, q, true);
  const { track, difficulty } = choice ?? { track: null, difficulty: "easy" as Difficulty };
  const ready = !!track && !!model?.installed;
  const { keys } = useBindings();

  useEffect(() => {
    if (!track) return;
    let gone = false;
    api.gameScores(track.id).then((b) => !gone && setBests(b));
    document.querySelector(`.play-list [data-id="${CSS.escape(track.id)}"]`)?.scrollIntoView({ block: "nearest" });
    return () => {
      gone = true;
    };
  }, [track]);

  usePad((b) => {
    if (!track || getState().picker || getState().askFlash || choosing.pad) return;
    const step = b === "up" || b === "left" ? -1 : 1;
    if (b === "up" || b === "down") {
      const next = list[list.findIndex((t) => t.id === track.id) + step];
      if (next) setChoice({ track: next, difficulty });
    } else if (b === "left" || b === "right") {
      const next = DIFFICULTIES[DIFFICULTIES.findIndex((d) => d.id === difficulty) + step];
      if (next) setChoice({ track, difficulty: next.id });
    } else if (b === "cross" && ready) {
      onStart();
    }
  });

  return (
    <div className="play-pick">
      <div className="play-head">
        <div>
          <h1>
            Play <span className="hot-text">along</span>
          </h1>
          <div className="muted" style={{ marginTop: 4 }}>
            Press what you feel. Every note is a drum, a word or a tone that's really in the song.
          </div>
        </div>
        <input className="search" placeholder="Search songs" value={q} onChange={(e) => setQ(e.target.value)} />
      </div>
      {bluetooth && <div className="notice">Over Bluetooth you feel the click of your own hits about 0.1 seconds late. The cable is better for this.</div>}
      <div className="play-cols">
        <div className="card play-list" onKeyDown={listKeys}>
          {list.length === 0 && (
            <div className="faint" style={{ padding: 16 }}>
              {library.length ? "No song with that name." : "Add songs in the Library first."}
            </div>
          )}
          {list.map((t) => (
            <div
              key={t.id}
              data-id={t.id}
              className={`queue-item ${track?.id === t.id ? "current" : ""}`}
              {...clickable(() => setChoice({ track: t, difficulty }))}
              aria-current={track?.id === t.id}
              onDoubleClick={() => ready && onStart()}
            >
              <Cover path={t.cover} size={36} radius={7} />
              <div style={{ minWidth: 0, flex: 1 }}>
                <div className="ellipsis" style={{ fontWeight: 560 }}>
                  {t.title}
                </div>
                <div className="ellipsis faint" style={{ fontSize: 12 }}>
                  {t.artist ?? "–"}
                </div>
              </div>
              {prepared[t.path] && <IconCheck className="play-ready" aria-label="Ready to play" />}
              <span className="faint tabular">{fmtTime(t.duration)}</span>
            </div>
          ))}
        </div>

        <div className="play-side">
          {track && (
            <div className="play-song">
              <Cover path={track.cover} size={104} radius={8} />
              <div style={{ minWidth: 0 }}>
                <div className="play-title">{track.title}</div>
                <div className="muted ellipsis">{[track.artist, track.album].filter(Boolean).join(" · ") || "–"}</div>
                <div className="stage-label">
                  {prepared[track.path] ? "Ready to play" : "Gets its notes first, once. About a third of the song's length"}
                </div>
              </div>
            </div>
          )}
          <div className="play-levels" role="radiogroup" aria-label="Difficulty">
            {DIFFICULTIES.map((d) => (
              <button
                key={d.id}
                className={`mode-card ${difficulty === d.id ? "on" : ""}`}
                role="radio"
                aria-checked={difficulty === d.id}
                disabled={!track}
                onClick={() => track && setChoice({ track, difficulty: d.id })}
              >
                <span className="instrument-name">
                  {d.label}
                  {bests[d.id] && (
                    <span className="play-best tabular" title={`Best: ${bests[d.id]!.score.toLocaleString("en-US")} points, ${Math.round(bests[d.id]!.accuracy * 100)}%`}>
                      {bests[d.id]!.grade}
                    </span>
                  )}
                </span>
                <span className="faint">{d.about}</span>
              </button>
            ))}
          </div>
          {model && !model.installed ? (
            <ModelSetup>To find the notes, Play along uses</ModelSetup>
          ) : (
            <div className="play-go">
              <button className="btn primary" disabled={!ready} onClick={onStart}>
                <IconGame /> Start
              </button>
              {connected && remote ? (
                <span className="faint">
                  <Key>▲</Key> <Key>▼</Key> song <Key>◀</Key> <Key>▶</Key> difficulty <Key>✕</Key> start
                </span>
              ) : (
                !connected && (
                  <span className="faint">
                    Played on the keyboard with {keys.map((k, i) => (
                      <Key key={i}>{keyName(k)}</Key>
                    ))}
                  </span>
                )
              )}
            </div>
          )}
          <LaneBindings />
        </div>
      </div>
    </div>
  );
}

function Preparing({ track, onCancel }: { track: Track; onCancel: () => void }) {
  const at = useStore((s) => s.songProgress[track.path]);
  const ready = useStore((s) => !!s.prepared[track.path]);
  return (
    <div className="stage-wait">
      <Cover path={track.cover} size={160} radius={10} />
      <h1>{track.title}</h1>
      {ready ? (
        <div className="muted">Getting ready</div>
      ) : (
        <>
          <div className="muted">{STAGE[at?.stage ?? "start"] ?? at?.stage}. This happens once per song.</div>
          <ProgressBar value={at?.progress ?? 0} />
          <div className="stage-label">{Math.round((at?.progress ?? 0) * 100)}%</div>
        </>
      )}
      <button className="btn" onClick={onCancel}>
        Cancel
      </button>
    </div>
  );
}

export function GameView() {
  const [choice, setChoice] = useState<Choice | null>(() => {
    const { library, player, prepared } = getState();
    const songs = library.filter((t) => !t.error);
    const track = songs.find((t) => t.id === player?.track?.id) ?? songs.find((t) => prepared[t.path]) ?? songs[0];
    return track ? { track, difficulty: "easy" } : null;
  });
  const [phase, showPhase] = useState<Phase>({ is: "pick" });
  const [score, setScore] = useState<Score | null>(null);
  const [paused, setPaused] = useState<Paused | null>(null);
  const [error, setError] = useState<string | null>(null);
  const highway = useRef<Highway | null>(null);
  const hits = useRef<Hit[]>([]);
  // Events can come before the page is drawn again, so they look here.
  const now = useRef(phase);
  const setPhase = useCallback((p: Phase) => {
    now.current = p;
    showPhase(p);
  }, []);

  const start = useCallback(() => {
    if (!choice) return;
    setError(null);
    setPaused(null);
    setScore(null);
    hits.current = [];
    setPhase({ is: "preparing" });
    api.gameStart(choice.track.id, choice.difficulty).catch((e) => {
      setError(String(e));
      setPhase({ is: "pick" });
    });
  }, [choice, setPhase]);
  const back = useCallback(() => {
    api.gameStop();
    setPhase({ is: "pick" });
  }, [setPhase]);

  useEffect(() => {
    const un = [
      on.game((ev) => {
        const p = now.current;
        // What's left of a game that was quit.
        if (p.is !== "preparing" && p.is !== "playing") return;
        switch (ev.type) {
          case "chart":
            setPhase({ is: "playing", chart: ev });
            break;
          case "state":
            highway.current?.setTime(ev.time, ev.at_ms, ev.playing);
            setScore((s) => (s?.score === ev.score.score && s.combo === ev.score.combo ? s : ev.score));
            break;
          case "judgment":
            hits.current.push(ev.hit);
            highway.current?.judge(ev.hit, ev.score.combo);
            setScore(ev.score);
            break;
          case "press":
            highway.current?.press(ev.lane, ev.down);
            break;
          case "paused":
            setPaused(ev.paused ? { noController: ev.no_controller } : null);
            break;
          case "quit":
            setPhase({ is: "pick" });
            break;
          case "error":
            setError(ev.message);
            setPhase({ is: "pick" });
            break;
        }
      }),
      on.gameOver((over) => {
        const p = now.current;
        if (p.is === "playing") setPhase({ is: "over", chart: p.chart, over });
      }),
    ];
    // The controller chooses the song here, instead of being the remote.
    api.pads(true);
    return () => {
      un.forEach((u) => u.then((f) => f()));
      api.pads(false);
      if (now.current.is !== "pick") api.gameStop();
    };
  }, [setPhase]);

  const covered = phase.is !== "pick";
  useEffect(() => {
    setState({ playing: covered });
    return () => setState({ playing: false });
  }, [covered]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const p = now.current;
      const go = e.key === "Escape" || e.code === "Space";
      // Space on a button presses that button.
      if (!go || p.is === "pick" || (e.code === "Space" && e.target instanceof HTMLButtonElement)) return;
      e.preventDefault();
      if (p.is === "playing") api.gamePause(!paused);
      else if (e.key === "Escape") back();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [paused, back]);

  // The lanes on the keyboard, while a game runs.
  const { keys } = useBindings();
  const playing = phase.is === "playing";
  useEffect(() => {
    if (!playing) return;
    const held = new Set<number>();
    const press = (e: KeyboardEvent, down: boolean) => {
      const lane = keys.indexOf(e.code);
      if (lane < 0 || e.metaKey || e.ctrlKey) return;
      e.preventDefault();
      if (e.repeat || held.has(lane) === down) return;
      if (down) held.add(lane);
      else held.delete(lane);
      api.gameKey(lane, down);
    };
    const down = (e: KeyboardEvent) => press(e, true);
    const up = (e: KeyboardEvent) => press(e, false);
    // A key let go outside the window would stay down.
    const away = () => {
      held.forEach((l) => api.gameKey(l, false));
      held.clear();
    };
    window.addEventListener("keydown", down);
    window.addEventListener("keyup", up);
    window.addEventListener("blur", away);
    return () => {
      away();
      window.removeEventListener("keydown", down);
      window.removeEventListener("keyup", up);
      window.removeEventListener("blur", away);
    };
  }, [playing, keys]);

  usePad((b) => {
    if (phase.is !== "over") return;
    if (b === "cross") start();
    if (b === "circle") back();
  });

  return (
    <>
      {error && (
        <div className="notice err-text" style={{ marginBottom: 14 }}>
          {error}
        </div>
      )}
      {phase.is === "pick" && <Picker choice={choice} setChoice={setChoice} onStart={start} />}
      {covered &&
        choice &&
        createPortal(
          <div className="stage-cover">
            <div className="stage-drag" data-tauri-drag-region />
            {phase.is === "preparing" && <Preparing track={choice.track} onCancel={back} />}
            {phase.is === "playing" && (
              <Stage
                chart={phase.chart}
                track={choice.track}
                score={score}
                paused={paused}
                onPause={(p) => api.gamePause(p)}
                onAgain={start}
                onQuit={back}
                highway={highway}
              />
            )}
            {phase.is === "over" && <ResultsPage over={phase.over} track={choice.track} chart={phase.chart} hits={hits.current} onAgain={start} onBack={back} />}
          </div>,
          document.body,
        )}
    </>
  );
}
