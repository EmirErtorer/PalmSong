// Timing lyrics by hand: press Space the moment each line starts. The voice
// scrolls past above the lines, so a line can be seen coming; the taps then
// snap to the notes they were meant for when they're saved.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { getState, livePosition, songPlaying, toast, useStore } from "../lib/store";
import type { Lyrics } from "../lib/types";
import { Segmented, useFrame } from "./Controls";
import { IconBack, IconCheck, IconPlay } from "./Icons";
import { usePicture, VoiceLane } from "./MusicScene";

/** How long after hearing a line people press, until Play has learned it (s). */
const REACTION = 0.12;
/** The song plays this long before the line to tap (s). */
const LEAD_IN = 3;

/** Taps not saved yet, by song: leaving the page or the song ending keeps
 *  them. `text` tells whether the lyrics are still the same. */
const drafts = new Map<string, { text: string; taps: Record<number, number>; line: number }>();

const clock = (t: number) => `${Math.floor(t / 60)}:${String(Math.floor(t % 60)).padStart(2, "0")}.${Math.floor((t % 1) * 10)}`;

/** Pauses at the end of the song: the next one would put the work on this
 *  one away. */
export function useStayOnSong() {
  useFrame(() => {
    const p = getState().player;
    if (p && songPlaying(p) && p.duration > 1 && livePosition() > p.duration - 0.4) api.transport("pause").catch(() => {});
  });
}

export function TapTiming({
  id,
  path,
  lyrics,
  delay,
  startAt,
  onDone,
  children,
}: {
  id: string;
  path: string;
  lyrics: Lyrics;
  /** The nudge the song's lyrics have, which saving makes part of them. */
  delay: number;
  /** The line being sung, where tapping starts. */
  startAt: number;
  onDone: (saved: boolean) => void;
  /** Shown at the left of the foot. */
  children?: React.ReactNode;
}) {
  const timed = lyrics.timing !== "none";
  const text = lyrics.lines.map((l) => l.text).join("\n");
  const picture = usePicture();
  const playing = useStore((s) => songPlaying(s.player));
  const speed = useStore((s) => s.player?.speed ?? 1);
  const learned = useStore((s) => s.settings?.game.timingMs ?? 0);
  const [slow, setSlow] = useState(false);
  const [saving, setSaving] = useState(false);
  const [draft, setDraft] = useState(() => {
    const d = drafts.get(path);
    return d?.text === text ? d : { text, taps: {}, line: Math.max(0, startAt) };
  });
  const { taps, line } = draft;
  const count = lyrics.lines.length;
  const tapped = Object.keys(taps).map(Number);
  const timeOf = (k: number): number | null => taps[k] ?? (timed ? lyrics.lines[k].start + delay : null);

  const change = (d: typeof draft) => {
    setDraft(d);
    if (Object.keys(d.taps).length) drafts.set(path, d);
    else drafts.delete(path);
  };

  // At its own speed again however this is left.
  useEffect(() => {
    api.playbackSpeed(slow ? 0.75 : 1).catch(() => {});
  }, [slow]);
  useEffect(() => () => void api.playbackSpeed(1).catch(() => {}), []);

  /** Plays from a little before line `k`. */
  const playTo = (k: number) => {
    // A line without a time comes after the last one that has one.
    let t: number | null = null;
    for (let j = k; t == null && j >= 0; j--) t = timeOf(j);
    api.seek(Math.max(0, (t ?? 0) - LEAD_IN)).catch(() => {});
    if (!playing) api.transport("play").catch(() => {});
  };
  const goTo = (k: number) => {
    change({ ...draft, line: k });
    playTo(k);
  };
  const tap = (pressedAt: number) => {
    if (line >= count) return;
    if (!playing) return playTo(line);
    const late = (performance.now() - pressedAt) / 1000 + (learned ? learned / 1000 : REACTION);
    const at = Math.max(0, livePosition() - late * speed);
    change({ ...draft, taps: { ...taps, [line]: at }, line: line + 1 });
  };
  const back = () => {
    const k = Math.max(0, line - 1);
    const rest = { ...taps };
    delete rest[k];
    change({ ...draft, taps: rest, line: k });
    const at = taps[k] ?? livePosition();
    api.seek(Math.max(0, at - LEAD_IN)).catch(() => {});
  };
  const save = async () => {
    setSaving(true);
    try {
      const move = timed ? delay : 0;
      const lines = lyrics.lines.map((l, k) => ({
        ...l,
        start: taps[k] ?? l.start + move,
        end: l.end + move,
        words: l.words.map((w) => ({ ...w, start: w.start + move, end: w.end + move })),
      }));
      const end = getState().player?.duration || lines[count - 1].start + 10;
      await api.lyricsSave(id, lines, lyrics.voices ?? [], !!lyrics.singersSet, { lines: tapped, timed, end });
      // A translation fixed by hand is found by its lines' times.
      const tr = lyrics.translation;
      if (tr?.edited) await api.translationSave(id, tr.lang, tr.lines);
      drafts.delete(path);
      toast(`Saved the timing of ${tapped.length === 1 ? "a line" : `${tapped.length} lines`} next to the song`);
      onDone(true);
    } catch (e) {
      toast(String(e), "error");
      setSaving(false);
    }
  };

  // Space and Backspace belong to the tapping while it's open.
  const act = useRef({ tap, back });
  act.current = { tap, back };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || getState().picker || e.metaKey || e.ctrlKey) return;
      if (e.code !== "Space" && e.key !== "Backspace") return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (e.repeat) return;
      if (e.code === "Space") act.current.tap(e.timeStamp);
      else act.current.back();
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  useStayOnSong();

  const list = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const el = list.current?.children[Math.min(line, count - 1)] as HTMLElement | undefined;
    if (el) list.current!.scrollTo({ top: el.offsetTop - list.current!.clientHeight / 2 + el.offsetHeight / 2, behavior: "smooth" });
  }, [line, count]);

  const marks = lyrics.lines.flatMap((l, k) => {
    const t = timeOf(k);
    return t == null ? [] : [{ t, text: l.text, on: k in taps }];
  });
  const done = line >= count;
  return (
    <>
      <div className="tap-how muted">
        {timed
          ? "For words that come too early or too late. Click a line to play up to it, then press Space the moment it starts. Only the lines you tap change."
          : "Press Space the moment each line starts. The words in it then follow the voice."}
      </div>
      <div className="tap-lane">
        <VoiceLane picture={picture} marks={marks} />
      </div>
      <div className="tap-lines" ref={list}>
        {lyrics.lines.map((l, k) => {
          const t = timeOf(k);
          return (
            <button key={k} className={`tap-line ${k === line ? "on" : ""} ${k in taps ? "tapped" : ""}`} onClick={() => goTo(k)} title="Tap from this line on">
              <span className="tabular tap-time">{t == null ? "–:––" : clock(t)}</span>
              <span className="tap-text">{l.text}</span>
              {k in taps && <IconCheck />}
            </button>
          );
        })}
      </div>
      <div className="tap-keys">
        <button className="btn" onClick={back} disabled={line === 0} title="Back one line, and a few seconds in the song">
          <IconBack />
          Back a line
          <kbd>⌫</kbd>
        </button>
        <button className="btn primary tap-btn" onPointerDown={(e) => tap(e.timeStamp)} disabled={done}>
          {!playing && !done && <IconPlay />}
          {done ? "Every line is done" : playing ? "Tap when the line starts" : "Play up to this line"}
          <kbd>Space</kbd>
        </button>
        <Segmented
          id="tap-speed"
          value={slow ? "slow" : "full"}
          options={[
            { value: "full", label: "Full speed" },
            { value: "slow", label: "75%" },
          ]}
          onChange={(v) => setSlow(v === "slow")}
        />
      </div>
      <div className="row lyrics-edit-foot">
        {children}
        <span className="faint" style={{ marginRight: "auto", fontSize: 12 }}>
          {tapped.length ? `${tapped.length} of ${count} lines tapped. ` : ""}
          {timed ? "The other lines keep their times." : "Lines you skip are spread between the tapped ones."}
        </span>
        <button
          className="btn small"
          onClick={() => {
            drafts.delete(path);
            onDone(false);
          }}
        >
          Cancel
        </button>
        <button className="btn small primary" onClick={save} disabled={!tapped.length || saving}>
          Save
        </button>
      </div>
    </>
  );
}
