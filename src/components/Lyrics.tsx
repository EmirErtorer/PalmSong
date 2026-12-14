// The song's words on the Feel stage: the line being sung, lit word by word
// on the music clock, with the next line below it.
import { useEffect, useState } from "react";
import { api } from "../lib/api";
import { livePosition, toast, useStore } from "../lib/store";
import type { Lyrics as LyricsData, LyricsState } from "../lib/types";
import { Segmented, useFrame } from "./Controls";

const HIDE_KEY = "palmsong.lyricsHidden";
const ORIGINAL_KEY = "palmsong.lyricsOriginalFirst";

const DELAY_KEY = "palmsong.lyricsDelay";
/** Each song's own lyrics nudge, in seconds: positive shows the words later. */
function readDelays(): Record<string, number> {
  try {
    return JSON.parse(localStorage.getItem(DELAY_KEY) ?? "{}") ?? {};
  } catch {
    return {};
  }
}
const STEP = 0.25;

type Editing = { what: "words" | "translation"; lines: string[] };

/** Which line is on at `t`: the last one started, held until the next. */
function lineAt(l: LyricsData, t: number): number {
  let i = -1;
  for (let k = 0; k < l.lines.length; k++) {
    if (l.lines[k].start - 0.15 <= t) i = k;
    else break;
  }
  // A line stays up through the pause after it, but not for ever.
  if (i >= 0 && t > l.lines[i].end + 4 && (l.lines[i + 1]?.start ?? Infinity) - t > 1.5) return -1;
  return i;
}

export function Lyrics() {
  const id = useStore((s) => (s.player?.listening ? null : (s.player?.track?.id ?? null)));
  const path = useStore((s) => s.player?.track?.path ?? "");
  const ready = useStore((s) => !!s.prepared[path]);
  const written = useStore((s) => s.lyricsAt[path] ?? 0);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [originalFirst, setOriginalFirst] = useState(() => localStorage.getItem(ORIGINAL_KEY) === "1");
  const [saved, setSaved] = useState(0);
  const [lyrics, setLyrics] = useState<LyricsData | null>(null);
  const [state, setLyricsState] = useState<LyricsState | null>(null);
  const work = useStore((s) => s.songProgress[path]);
  const stage = work?.stage ?? null;
  const [hidden, setHidden] = useState(() => localStorage.getItem(HIDE_KEY) === "1");
  const [at, setAt] = useState<{ line: number; word: number }>({ line: -1, word: -1 });
  const [delay, setDelayState] = useState(0);
  useEffect(() => setDelayState(readDelays()[path] ?? 0), [path]);
  const setDelay = (d: number) => {
    const v = Math.round(Math.max(-10, Math.min(10, d)) * 100) / 100;
    const all = readDelays();
    if (v === 0) delete all[path];
    else all[path] = v;
    localStorage.setItem(DELAY_KEY, JSON.stringify(all));
    setDelayState(v);
  };

  // Again once the song map is ready: plain lyrics are lined up with it.
  useEffect(() => {
    setLyrics(null);
    setEditing(null);
    if (!id) return;
    let live = true;
    api
      .lyrics(id)
      .then((l) => live && setLyrics(l))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [id, ready, written, saved]);

  // What's happening when there are none yet.
  useEffect(() => {
    setLyricsState(null);
    if (!id) return;
    let live = true;
    api
      .lyricsState(id)
      .then((x) => live && setLyricsState(x))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [id, ready, written, saved, stage]);

  useFrame(() => {
    if (!lyrics || hidden || editing || lyrics.timing === "none") return;
    const t = livePosition() - delay;
    const line = lineAt(lyrics, t);
    const words = line >= 0 ? lyrics.lines[line].words : [];
    let word = -1;
    for (let k = 0; k < words.length && words[k].start <= t; k++) word = k;
    if (line !== at.line || word !== at.word) setAt({ line, word });
  });

  if (!lyrics) {
    if (state !== "waiting" && state !== "noneFound") return null;
    const pct = Math.round((work?.progress ?? 0) * 100);
    const text =
      state === "noneFound"
        ? "PalmSong listened to this song and heard no words to write down."
        : stage === "lyrics"
          ? `Writing the lyrics from the singing… ${pct}%`
          : stage
            ? `Getting the voice out of the song to write its lyrics… ${pct}%`
            : ready
              ? "Lyrics for this song are waiting their turn."
              : "Lyrics will be written when this song is prepared for Song mode.";
    return (
      <div className="lyrics">
        <div className="lyrics-wait muted">{text}</div>
        {stage && state === "waiting" && (
          <div className="progress lyrics-progress">
            <div className="progress-fill" style={{ width: `${pct}%` }} />
          </div>
        )}
      </div>
    );
  }
  const toggle = () => {
    localStorage.setItem(HIDE_KEY, hidden ? "0" : "1");
    setHidden(!hidden);
  };
  if (hidden) {
    return (
      <div className="lyrics hidden">
        <button className="lyrics-toggle" onClick={toggle} title="Show the song's words">
          Lyrics
        </button>
      </div>
    );
  }
  if (lyrics.timing === "none") {
    return (
      <div className="lyrics">
        <div className="lyrics-wait muted">The words will follow the singing once this song is ready for Song mode.</div>
        <button className="lyrics-toggle" onClick={toggle} title="Hide the words">
          Hide
        </button>
      </div>
    );
  }
  const tr = lyrics.translation && lyrics.translation.lines.some((x) => x) ? lyrics.translation : null;
  const edit = (what: Editing["what"]) =>
    setEditing({ what, lines: what === "translation" && tr ? [...tr.lines] : lyrics.lines.map((l) => l.text) });
  const save = async () => {
    if (!editing || !id) return;
    try {
      if (editing.what === "translation" && tr) {
        await api.translationSave(id, tr.lang, editing.lines);
        toast("Saved the translation next to the song");
      } else {
        const lines = lyrics.lines.map((l, k) => ({ ...l, text: editing.lines[k].trim() })).filter((l) => l.text);
        await api.lyricsSave(id, lines);
        toast("Saved the lyrics next to the song");
      }
      setSaved(Date.now());
    } catch (e) {
      toast(String(e), "error");
    }
  };
  if (editing) {
    return (
      <div className="lyrics editing">
        <div
          className="lyrics-edit-list"
          ref={(el) => {
            // Open at the line being sung.
            if (el && !el.dataset.placed) {
              el.dataset.placed = "1";
              (el.children[Math.max(0, at.line)] as HTMLElement | undefined)?.scrollIntoView({ block: "center" });
            }
          }}
        >
          {lyrics.lines.map((l, k) => (
            <label key={k} className="lyrics-edit-row">
              <span className="faint tabular">
                {Math.floor(l.start / 60)}:{String(Math.floor(l.start % 60)).padStart(2, "0")}
              </span>
              <span className="lyrics-edit-field">
                <input
                  value={editing.lines[k]}
                  onChange={(e) => setEditing({ ...editing, lines: editing.lines.map((x, j) => (j === k ? e.target.value : x)) })}
                />
                {editing.what === "translation" && <span className="lyrics-edit-orig faint">{l.text}</span>}
              </span>
            </label>
          ))}
        </div>
        <div className="row lyrics-edit-foot">
          {tr && (
            <Segmented<Editing["what"]>
              id="lyrics-edit-what"
              value={editing.what}
              options={[
                { value: "words", label: "Words" },
                { value: "translation", label: "Translation" },
              ]}
              onChange={edit}
            />
          )}
          <span className="faint" style={{ marginRight: "auto", fontSize: 12 }}>
            Saved as an .lrc file next to the song.{editing.what === "words" ? " Empty a line to remove it." : ""}
          </span>
          <button className="btn small" onClick={() => setEditing(null)}>
            Cancel
          </button>
          <button className="btn small primary" onClick={save}>
            Save
          </button>
        </div>
      </div>
    );
  }
  const cur = at.line >= 0 ? lyrics.lines[at.line] : null;
  const next = lyrics.lines[at.line + 1] ?? null;
  const curTr = tr && at.line >= 0 ? tr.lines[at.line] : "";
  const nextTr = tr ? tr.lines[at.line + 1] : "";
  // Line by line: a translation lights up whole, as word order changes.
  const original = cur ? (
    cur.words.length ? (
      cur.words.map((w, k) => (
        <span key={k} className={k < at.word ? "sung" : k === at.word ? "singing" : ""}>
          {w.text}{" "}
        </span>
      ))
    ) : (
      <span className="sung">{cur.text}</span>
    )
  ) : null;
  const translated = curTr ? <span className="sung">{curTr}</span> : null;
  const big = tr && !originalFirst && translated ? translated : original;
  const small = tr ? (big === translated ? original : translated) : null;
  const bigNext = tr && !originalFirst && nextTr ? nextTr : next?.text;
  const marks = [
    stage === "translate" ? `Translating ${Math.round((work?.progress ?? 0) * 100)}%` : null,
    lyrics.source === "written" ? "Written by PalmSong" : null,
    tr ? (tr.edited ? "Your translation" : "Machine translated") : null,
  ].filter(Boolean);
  const swap = () => {
    localStorage.setItem(ORIGINAL_KEY, originalFirst ? "0" : "1");
    setOriginalFirst(!originalFirst);
  };
  return (
    <div className={tr ? "lyrics translated" : "lyrics"}>
      <div className="lyrics-now" key={at.line}>
        {big ?? (cur ? null : <span className="lyrics-rest">·  ·  ·</span>)}
      </div>
      {small && (
        <div className="lyrics-sub" key={`s${at.line}`}>
          {small}
        </div>
      )}
      <div className="lyrics-next">{bigNext ?? " "}</div>
      {marks.length > 0 && (
        <span className="lyrics-by" title="Made by PalmSong on this computer; some words may be wrong">
          {marks.join(" · ")}
        </span>
      )}
      <div className="lyrics-tools">
        {tr && (
          <button className="lyrics-toggle" onClick={swap} title={originalFirst ? "Show the translation large" : "Show the original words large"}>
            {originalFirst ? "Translation" : "Original"}
          </button>
        )}
        <div className="lyrics-delay" title="If the words come too early or too late for this song, move them. Remembered for this song.">
          <button className="lyrics-toggle" onClick={() => setDelay(delay - STEP)} aria-label="Show the words sooner">
            −
          </button>
          <button className="lyrics-delay-value" onClick={() => setDelay(0)} disabled={delay === 0} title={delay === 0 ? "Words on time" : "Back to no change"}>
            {delay === 0 ? "Timing" : `${delay > 0 ? "+" : "−"}${Math.abs(delay).toFixed(2)} s`}
          </button>
          <button className="lyrics-toggle" onClick={() => setDelay(delay + STEP)} aria-label="Show the words later">
            +
          </button>
        </div>
        <button className="lyrics-toggle" onClick={() => edit("words")} title="Fix the words">
          Edit
        </button>
        <button className="lyrics-toggle" onClick={toggle} title={lyrics.timing === "aligned" ? "Timed from the singing. Hide the words" : "Hide the words"}>
          Hide
        </button>
      </div>
    </div>
  );
}
