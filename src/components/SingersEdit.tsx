// Who sings each line, set by hand: pick a singer, then click or drag over
// their lines. What's saved here is used as it is; nothing is guessed over it.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../lib/api";
import { getState, songPlaying, toast } from "../lib/store";
import { TOGETHER, type Lyrics } from "../lib/types";
import { useFrame } from "./Controls";
import { IconPlus, IconX } from "./Icons";
import { useStayOnSong } from "./TapTiming";

/** Singers a song can have, each with a colour (--singer-0..3). */
export const MOST_SINGERS = 4;

/** The classes a line or a tag gets for who sings it. */
export const singerClass = (v: number | null | undefined) => (v == null ? "" : v === TOGETHER ? "singer all" : `singer s${v % MOST_SINGERS}`);

type Draft = { text: string; names: string[]; who: number[] };

/** Marks not saved yet, by song: leaving the page keeps them. */
const drafts = new Map<string, Draft>();

/** Where marking starts: from who sings what so far. A line nobody was
 *  heard on goes with the one before it. */
function begin(l: Lyrics, text: string): Draft {
  const heard = l.lines.map((x) => x.voice).filter((v): v is number => v != null && v !== TOGETHER);
  const solo = !!l.singersSet && !l.lines.some((x) => x.voice != null);
  const count = solo ? 1 : Math.min(MOST_SINGERS, Math.max(2, l.voices?.length ?? 0, ...heard.map((v) => v + 1)));
  let last = 0;
  const who = l.lines.map((x) => {
    const v = x.voice == null ? last : x.voice === TOGETHER ? TOGETHER : Math.min(x.voice, count - 1);
    if (v !== TOGETHER) last = v;
    return v;
  });
  return { text, names: Array.from({ length: count }, (_, k) => l.voices?.[k] ?? ""), who };
}

export function SingersEdit({
  id,
  path,
  lyrics,
  delay,
  lineNow,
  onDone,
  children,
}: {
  id: string;
  path: string;
  lyrics: Lyrics;
  /** How much later the song's words are shown (s). */
  delay: number;
  /** The line being sung at this moment, -1 for none. */
  lineNow: () => number;
  onDone: (saved: boolean) => void;
  /** Shown at the left of the foot. */
  children?: React.ReactNode;
}) {
  const text = lyrics.lines.map((l) => l.text).join("\n");
  const [draft, setDraft] = useState<Draft>(() => {
    const d = drafts.get(path);
    return d?.text === text ? d : begin(lyrics, text);
  });
  const { names, who } = draft;
  // The second singer first: every line starts out as someone's.
  const [brush, setBrush] = useState(names.length > 1 ? 1 : 0);
  const [sung, setSung] = useState(() => lineNow());
  const [saving, setSaving] = useState(false);
  const change = (d: Partial<Draft>) => {
    const next = { ...draft, ...d };
    drafts.set(path, next);
    setDraft(next);
  };
  useStayOnSong();
  useFrame(() => {
    const k = lineNow();
    if (k !== sung) setSung(k);
  });

  // A drag gives every line from where it began to the pointer.
  const drag = useRef<{ from: number; who: number[] } | null>(null);
  const dragTo = (k: number) => {
    const d = drag.current;
    if (!d) return;
    const [a, b] = [Math.min(d.from, k), Math.max(d.from, k)];
    change({ who: d.who.map((v, j) => (j >= a && j <= b ? brush : v)) });
  };
  useEffect(() => {
    const up = () => (drag.current = null);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
    return () => {
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
    };
  }, []);

  const list = useRef<HTMLDivElement>(null);
  // Follow the song while the number keys are in use, not under the pointer.
  const follow = useRef(false);
  const show = (k: number, smooth: boolean) => {
    const el = list.current?.children[k] as HTMLElement | undefined;
    if (el) list.current!.scrollTo({ top: el.offsetTop - list.current!.clientHeight / 2 + el.offsetHeight / 2, behavior: smooth ? "smooth" : "auto" });
  };
  useLayoutEffect(() => show(sung, false), []); // eslint-disable-line react-hooks/exhaustive-deps
  useEffect(() => {
    if (follow.current && sung >= 0) show(sung, true);
  }, [sung]);

  // 1 to 4 give the line being sung (or the one the keyboard is on) to a
  // singer, 0 to everyone.
  const onKey = useRef<(e: KeyboardEvent) => void>(() => {});
  onKey.current = (e) => {
    const el = e.target as HTMLElement;
    if (el?.tagName === "INPUT" || el?.tagName === "TEXTAREA" || getState().picker || e.metaKey || e.ctrlKey || e.altKey) return;
    if (!/^[0-4]$/.test(e.key)) return;
    const v = e.key === "0" ? TOGETHER : Number(e.key) - 1;
    if (v === TOGETHER ? names.length < 2 : v >= names.length) return;
    e.preventDefault();
    const row = el?.matches?.(":focus-visible") ? el.closest<HTMLElement>("[data-line]") : null;
    const k = row ? Number(row.dataset.line) : lineNow();
    setBrush(v);
    follow.current = !row;
    if (k >= 0) change({ who: who.map((x, j) => (j === k ? v : x)) });
  };
  useEffect(() => {
    const key = (e: KeyboardEvent) => onKey.current(e);
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, []);

  const add = () => {
    change({ names: [...names, ""] });
    setBrush(names.length);
  };
  /** Their lines go to the first singer left. */
  const remove = (v: number) => {
    const left = names.filter((_, j) => j !== v);
    change({ names: left, who: who.map((x) => (left.length < 2 || x === v ? 0 : x !== TOGETHER && x > v ? x - 1 : x)) });
    setBrush(left.length > 1 ? 1 : 0);
  };
  const nameOf = (v: number) => (v === TOGETHER ? "Together" : names[v].trim() || `Singer ${v + 1}`);
  const linesOf = (v: number) => who.filter((x) => x === v).length;

  const store = async (byHand: boolean) => {
    setSaving(true);
    try {
      // Everything sung by one is a song with one singer.
      const several = byHand && new Set(who).size > 1;
      const lines = lyrics.lines.map((l, k) => ({ ...l, voice: several ? who[k] : undefined }));
      await api.lyricsSave(id, lines, several ? names.map((n) => n.trim()) : [], byHand);
      drafts.delete(path);
      toast(byHand ? "Saved who sings what next to the song" : "PalmSong tells the singers apart in this song");
      onDone(true);
    } catch (e) {
      toast(String(e), "error");
      setSaving(false);
    }
  };
  const playFrom = (t: number) => {
    api.seek(Math.max(0, t - 0.2)).catch(() => {});
    if (!songPlaying(getState().player)) api.transport("play").catch(() => {});
  };

  return (
    <>
      <div className="tap-how muted">
        {names.length > 1 ? "Choose a singer, then click their lines, or drag over several." : "Add a singer to mark the lines they sing."}
        {names.length > 1 && ` While the song plays, ${names.length > 2 ? `1 to ${names.length}` : "1 and 2"} mark the line being sung, and 0 marks one sung together.`}
      </div>
      <div className="singers-pick" role="radiogroup" aria-label="Singer">
        {names.map((n, v) => (
          <div key={v} className={`singers-one ${singerClass(v)} ${brush === v ? "on" : ""}`} onClick={() => setBrush(v)}>
            <button role="radio" aria-checked={brush === v} aria-label={`Mark lines of ${nameOf(v)}`} className="singers-dot" />
            <input
              value={n}
              maxLength={40}
              placeholder={`Singer ${v + 1}`}
              aria-label={`Name of singer ${v + 1}`}
              onFocus={() => setBrush(v)}
              onChange={(e) => change({ names: names.map((x, j) => (j === v ? e.target.value : x)) })}
            />
            <span className="faint tabular" title="Lines">
              {linesOf(v)}
            </span>
            {names.length > 1 && (
              <button
                className="singers-x"
                aria-label={`Remove ${nameOf(v)}`}
                title={`Remove ${nameOf(v)}. Their lines go to ${nameOf(v === 0 ? 1 : 0)}`}
                onClick={(e) => (e.stopPropagation(), remove(v))}
              >
                <IconX />
              </button>
            )}
          </div>
        ))}
        {names.length > 1 && (
          <div className={`singers-one singer all ${brush === TOGETHER ? "on" : ""}`} onClick={() => setBrush(TOGETHER)} title="Lines they sing at the same time">
            <button role="radio" aria-checked={brush === TOGETHER} aria-label="Mark lines sung together" className="singers-dot" />
            <span>Together</span>
            <span className="faint tabular">{linesOf(TOGETHER)}</span>
          </div>
        )}
        {names.length < MOST_SINGERS && (
          <button className="btn small" onClick={add}>
            <IconPlus />
            Add a singer
          </button>
        )}
      </div>
      <div
        className="singers-lines"
        ref={list}
        onWheel={() => (follow.current = false)}
        onPointerDown={() => (follow.current = false)}
      >
        {lyrics.lines.map((l, k) => (
          <div key={k} data-line={k} className={`singers-line ${names.length > 1 ? singerClass(who[k]) : ""} ${k === sung ? "on" : ""}`}>
            <button className="tabular tap-time" title="Play from this line" onClick={() => playFrom(l.start + delay)}>
              {Math.floor(l.start / 60)}:{String(Math.floor(l.start % 60)).padStart(2, "0")}
            </button>
            <button
              className="singers-text"
              aria-label={`${l.text}. ${nameOf(who[k])}`}
              // The number keys then mark the line being sung, not this one or
              // a name.
              onMouseDown={(e) => {
                e.preventDefault();
                (document.activeElement as HTMLElement | null)?.blur();
              }}
              onPointerDown={(e) => {
                if (e.button !== 0) return;
                drag.current = { from: k, who };
                dragTo(k);
              }}
              onPointerEnter={(e) => e.buttons & 1 && dragTo(k)}
              // From the keyboard there's no pointer before it.
              onClick={(e) => e.detail === 0 && change({ who: who.map((v, j) => (j === k ? brush : v)) })}
            >
              <span>{l.text}</span>
              {names.length > 1 && <small>{nameOf(who[k])}</small>}
            </button>
          </div>
        ))}
      </div>
      <div className="row lyrics-edit-foot">
        {children}
        <span className="faint" style={{ marginRight: "auto", fontSize: 12 }}>
          {names.length < 2 ? "One singer: the words stay in one colour." : "Your choice is always used for this song."}
        </span>
        {lyrics.singersSet && (
          <button className="btn small" disabled={saving} onClick={() => store(false)} title="Forget what you set, and let PalmSong tell the singers apart">
            Let PalmSong decide
          </button>
        )}
        <button
          className="btn small"
          onClick={() => {
            drafts.delete(path);
            onDone(false);
          }}
        >
          Cancel
        </button>
        <button className="btn small primary" disabled={saving} onClick={() => store(true)} title="Saved in the .lrc file next to the song">
          Save
        </button>
      </div>
    </>
  );
}
