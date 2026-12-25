// Timing lyrics by hand: press Space as each line starts. The voice scrolls past above, so a line
// can be seen coming; taps snap to their notes when saved.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, fmtTime } from "../../lib/api";
import { getState, livePosition, songPlaying, toast, useStore } from "../../lib/store";
import { Segmented } from "../Controls";
import { IconBack, IconCheck, IconPlay } from "../Icons";
import { usePicture } from "../music/usePicture";
import { VoiceLane } from "../music/VoiceLane";
import { EditFoot, showLine, useStayOnSong, type EditorProps } from "./Editing";
import { fromRust, num, tx, txn } from "../../i18n";

/** How long after hearing a line people press, until Play has learned it (s). */
const REACTION = 0.12;
/** The song plays this long before the line to tap (s). */
const LEAD_IN = 3;

/** A tap that moves its line by less isn't worth moving others for (s). */
const WORTH_MOVING = 0.3;

interface Draft {
  /** Tells whether the lyrics are still the same. */
  text: string;
  taps: Record<number, number>;
  /** Tapped lines that take the ones after them along, up to this line. */
  along: Record<number, number>;
  line: number;
  /** The last tap that moved its line: the ones after it can move too. */
  moved?: { line: number; by: number } | null;
}

/** Taps not saved yet, by song: leaving the page or the song ending keeps
 *  them. */
const drafts = new Map<string, Draft>();

const clock = (t: number) => `${fmtTime(t)}.${Math.floor((t % 1) * 10)}`;

/** `startAt`: the line being sung, where tapping starts. Saving makes the
 *  delay part of the times. */
export function TapTiming({ id, path, lyrics, delay, startAt, onDone, children }: EditorProps & { startAt: number }) {
  // Guessed times are no help: lines between taps are spread out instead.
  const timed = lyrics.timing !== "none" && lyrics.timing !== "guessed";
  const text = lyrics.lines.map((l) => l.text).join("\n");
  const picture = usePicture();
  const playing = useStore((s) => songPlaying(s.player));
  const speed = useStore((s) => s.player?.speed ?? 1);
  const learned = useStore((s) => s.settings?.game.timingMs ?? 0);
  const [slow, setSlow] = useState(false);
  const [saving, setSaving] = useState(false);
  const [draft, setDraft] = useState<Draft>(() => {
    const d = drafts.get(path);
    return d?.text === text ? d : { text, taps: {}, along: {}, line: Math.max(0, startAt) };
  });
  const { taps, along, moved, line } = draft;
  const count = lyrics.lines.length;
  const tapped = Object.keys(taps).map(Number);
  const was = (k: number) => lyrics.lines[k].start + delay;
  /** The nearest tapped line before `k` that takes it along. */
  const takenBy = (k: number) =>
    k in taps
      ? undefined
      : Object.keys(along)
          .map(Number)
          .filter((f) => f < k && k < along[f])
          .pop();
  const taken = lyrics.lines.filter((_, k) => takenBy(k) != null).length;
  const timeOf = (k: number): number | null => {
    if (k in taps || !timed) return taps[k] ?? null;
    const from = takenBy(k);
    return Math.max(0, was(k) + (from == null ? 0 : taps[from] - was(from)));
  };
  /** The first line after `k` that's tapped already, or the end. */
  const nextTapped = (k: number) => tapped.find((j) => j > k) ?? count;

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
    const by = timed ? at - (timeOf(line) ?? at) : 0;
    const follow = Math.abs(by) >= WORTH_MOVING && nextTapped(line) > line + 1;
    change({ ...draft, taps: { ...taps, [line]: at }, line: line + 1, moved: follow ? { line, by } : null });
  };
  /** The lines after the one that just moved come along, or stay after all. */
  const moveAfter = () => {
    if (!moved) return;
    const rest = { ...along };
    if (moved.line in rest) delete rest[moved.line];
    else rest[moved.line] = nextTapped(moved.line);
    change({ ...draft, along: rest });
  };
  const back = () => {
    const k = Math.max(0, line - 1);
    const rest = { ...taps };
    delete rest[k];
    const stay = { ...along };
    delete stay[k];
    change({ ...draft, taps: rest, along: stay, line: k, moved: null });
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
      await api.lyricsSave(id, lines, lyrics.voices ?? [], !!lyrics.singersSet, {
        lines: tapped,
        along: Object.entries(along).map(([from, to]) => ({ from: Number(from), to, was: was(Number(from)) })),
        timed,
        end,
      });
      // A translation fixed by hand is found by its lines' times.
      const tr = lyrics.translation;
      if (tr?.edited) await api.translationSave(id, tr.lang, tr.lines);
      drafts.delete(path);
      const changed = tapped.length + taken;
      toast(txn(changed, "Saved the timing of {n} line next to the song", "Saved the timing of {n} lines next to the song"));
      onDone(true);
    } catch (e) {
      toast(fromRust(e), "error");
      setSaving(false);
    }
  };

  // Space, Backspace and M belong to the tapping while it's open.
  const act = useRef({ tap, back, moveAfter });
  act.current = { tap, back, moveAfter };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement)?.tagName;
      if (tag === "INPUT" || tag === "TEXTAREA" || getState().picker || e.metaKey || e.ctrlKey) return;
      const does = e.code === "Space" ? "tap" : e.key === "Backspace" ? "back" : e.key.toLowerCase() === "m" ? "moveAfter" : null;
      if (!does) return;
      e.preventDefault();
      e.stopImmediatePropagation();
      if (e.repeat) return;
      act.current[does](e.timeStamp);
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  }, []);

  useStayOnSong();

  const list = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => showLine(list, Math.min(line, count - 1)), [line, count]);

  const marks = lyrics.lines.flatMap((l, k) => {
    const t = timeOf(k);
    return t == null ? [] : [{ t, text: l.text, on: k in taps }];
  });
  const done = line >= count;
  return (
    <>
      <div className="tap-how muted">
        {timed
          ? tx("Click a line, then press Space as it starts. You can move the lines after it too.")
          : tx("Press Space as each line starts.")}
      </div>
      <div className="tap-lane">
        <VoiceLane picture={picture} marks={marks} />
      </div>
      <div className="tap-lines" ref={list}>
        {lyrics.lines.map((l, k) => {
          const t = timeOf(k);
          return (
            <button key={k} className={`tap-line ${k === line ? "on" : ""} ${k in taps ? "tapped" : ""}`} onClick={() => goTo(k)} title={tx("Tap from this line on")}>
              <span className="tabular tap-time">{t == null ? "–:––" : clock(t)}</span>
              <span className="tap-text">{l.text}</span>
              {k in taps && <IconCheck />}
            </button>
          );
        })}
      </div>
      <div className="tap-keys">
        <button className="btn" onClick={back} disabled={line === 0} title={tx("Back one line, and a few seconds in the song")}>
          <IconBack />{tx("Back a line")}<kbd>⌫</kbd>
        </button>
        <button className="btn primary tap-btn" onPointerDown={(e) => tap(e.timeStamp)} disabled={done}>
          {!playing && !done && <IconPlay />}
          {done ? tx("Every line is done") : playing ? tx("Tap when the line starts") : tx("Play up to this line")}
          <kbd>{tx("Space")}</kbd>
        </button>
        <Segmented
          id="tap-speed"
          value={slow ? "slow" : "full"}
          options={[
            { value: "full", label: tx("Full speed") },
            { value: "slow", label: "75%" },
          ]}
          onChange={(v) => setSlow(v === "slow")}
        />
      </div>
      <EditFoot
        hint={
          <>
            {tapped.length > 0 &&
              (taken ? tx("{n} of {total} lines tapped, {moved} moved along.", { n: tapped.length, total: count, moved: taken }) : tx("{n} of {total} lines tapped.", { n: tapped.length, total: count })) + " "}
            {timed ? !moved && tx("The other lines keep their times.") : tx("Skipped lines are timed automatically.")}
          </>
        }
        canSave={tapped.length > 0 && !saving}
        onCancel={() => {
          drafts.delete(path);
          onDone(false);
        }}
        onSave={save}
        more={
          moved && (
            <button className={`btn small tap-along ${moved.line in along ? "on" : ""}`} aria-pressed={moved.line in along} onClick={moveAfter} title={tx("They move by as much as the line you just tapped, up to the next one you've tapped")}>
              {moved.line in along && <IconCheck />}{tx("Move the lines after it too")}<span className="tabular">{`${moved.by > 0 ? "+" : "−"}${num(Math.abs(moved.by), 1)} s`}</span>
              <kbd>M</kbd>
            </button>
          )
        }
      >
        {children}
      </EditFoot>
    </>
  );
}
