// The song's words on the Feel stage: the line being sung, lit word by word
// on the music clock, with the next line below it.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, coverUrl } from "../lib/api";
import { livePosition, openPicker, setState, toast, useStore } from "../lib/store";
import { LyricsSettings } from "./LyricsSettings";
import { IconClock, IconExpand, IconMinus, IconPencil, IconPlus, IconShare, IconSliders, IconSwap, IconTap, IconX } from "./Icons";
import { TOGETHER, type Lyrics as LyricsData, type LyricsState } from "../lib/types";
import { shareLyric } from "./ShareCard";
import { SingersEdit, singerClass } from "./SingersEdit";
import { TapTiming } from "./TapTiming";
import { HideButton, Segmented, useDismiss, useFrame, useHidden } from "./Controls";

const HIDE_KEY = "palmsong.lyricsHidden";
// v2: the translation leads again for everyone; an older switch came from testing.
const ORIGINAL_KEY = "palmsong.lyricsOriginalFirst2";

// v2: nudges made before lyrics were timed by their words are dropped.
const DELAY_KEY = "palmsong.lyricsDelay2";
/** Each song's own lyrics nudge, in seconds: positive shows the words later. */
function readDelays(): Record<string, number> {
  try {
    return JSON.parse(localStorage.getItem(DELAY_KEY) ?? "{}") ?? {};
  } catch {
    return {};
  }
}
const STEP = 0.25;
const TAP = "Words out of time? Press Space as each line starts, and they follow";

/** How much later this song's words were set to come (s). */
export const delayOf = (path: string) => readDelays()[path] ?? 0;

/** Who sings, with each singer's colour: their names when the lyrics give
 *  them, else "Two voices". Nothing for a song with one singer. A click
 *  corrects it. */
function Singers({ lyrics, onEdit }: { lyrics: LyricsData; onEdit: () => void }) {
  const used = [...new Set(lyrics.lines.map((l) => l.voice).filter((v): v is number => v != null))].sort((a, b) => a - b);
  if (used.length < 2) return null;
  const names = lyrics.voices ?? [];
  const named = names.some((n) => n);
  const count = used.filter((v) => v !== TOGETHER).length;
  return (
    <button className="lyrics-singers" onClick={onEdit} title="Each line in the colour of who sings it. Click to change who sings what">
      {used.map((v) => (
        <span key={v} className={`singer-tag ${singerClass(v)}`}>
          <i />
          {named && <span>{v === TOGETHER ? "Together" : names[v] || `Singer ${v + 1}`}</span>}
        </span>
      ))}
      {!named && <span>{count < 3 ? "Two voices" : `${count} voices`}</span>}
    </button>
  );
}

/** Text goes down to this much of its full size to keep lines on one row;
 *  longer ones take two. */
const SMALLEST = 0.7;

/** How much of its full size the song's text gets, so its lines stay on one
 *  row: from the longest one that can. The same for every line, so the size
 *  doesn't jump from line to line. */
function fitOf(box: HTMLElement, track: HTMLElement, texts: string[]): number {
  const style = getComputedStyle(track);
  const room = track.clientWidth - parseFloat(style.paddingLeft) - parseFloat(style.paddingRight);
  if (room <= 0) return 1;
  const probe = document.createElement("div");
  probe.className = "ly-line on ly-probe";
  for (const t of texts) {
    const el = document.createElement("div");
    el.className = "ly-main";
    el.textContent = t;
    probe.append(el);
  }
  box.append(probe);
  // A little over, for rounding and the spaces between lit words.
  const fits = [...probe.children].map((el) => room / ((el as HTMLElement).offsetWidth + 6));
  probe.remove();
  return Math.min(1, ...fits.filter((f) => f >= SMALLEST));
}

/** All the lines in a column that rolls so the one being sung sits in the
 * middle. A translation hangs under its own line, so the pair reads as one;
 * click a line to go there. */
function Roll({
  lyrics,
  tr,
  at,
  translationFirst,
  delay,
  big,
}: {
  lyrics: LyricsData;
  tr: LyricsData["translation"] | null;
  at: { line: number; word: number };
  translationFirst: boolean;
  delay: number;
  big: boolean;
}) {
  const box = useRef<HTMLDivElement>(null);
  const track = useRef<HTMLDivElement>(null);
  const [y, setY] = useState(0);
  // In a pause between lines stay on the last one, not back to the top.
  const last = useRef(0);
  if (at.line >= 0) last.current = at.line;
  const focus = last.current;
  const [fit, setFit] = useState(1);
  useLayoutEffect(() => {
    if (!box.current || !track.current) return;
    const texts = lyrics.lines.map((l, k) => (translationFirst && tr?.lines[k]) || l.text);
    const measure = () => box.current && track.current && setFit(fitOf(box.current, track.current, texts));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(box.current);
    return () => ro.disconnect();
  }, [lyrics, tr, translationFirst, big]);
  useLayoutEffect(() => {
    const place = () => {
      const el = track.current?.children[focus] as HTMLElement | undefined;
      const h = box.current?.clientHeight ?? 0;
      if (el) setY(h * (big ? 0.42 : 0.5) - (el.offsetTop + el.offsetHeight / 2));
    };
    place();
    const ro = new ResizeObserver(place);
    if (box.current) ro.observe(box.current);
    return () => ro.disconnect();
  }, [focus, big, translationFirst, lyrics, tr, fit]);
  const other = (k: number) => (translationFirst ? lyrics.lines[k].text : tr?.lines[k]);
  return (
    <div className={`lyrics-roll ${big ? "big" : ""}`} ref={box}>
      <div className="lyrics-track" ref={track} style={{ transform: `translateY(${y}px)`, "--fit": fit } as React.CSSProperties}>
        {lyrics.lines.map((l, k) => {
          const on = k === at.line;
          const dist = Math.min(3, Math.abs(k - focus));
          const main = translationFirst ? (
            <span className={on ? "sung" : ""}>{tr?.lines[k] || l.text}</span>
          ) : on && l.words.length ? (
            l.words.map((w, j) => (
              <span key={j} className={j < at.word ? "sung" : j === at.word ? "singing" : ""}>
                {w.text}{" "}
              </span>
            ))
          ) : (
            <span className={on ? "sung" : ""}>{l.text}</span>
          );
          const sub = other(k);
          return (
            <div
              key={k}
              className={`ly-line d${dist} ${on ? "on" : k < at.line ? "past" : ""} ${singerClass(l.voice)}`}
              onClick={() => api.seek(Math.max(0, l.start + delay - 0.2)).catch(() => {})}
              title="Go to this line"
            >
              <div className="ly-main">{main}</div>
              {/* Hidden when it says the same as the big line (a line left untranslated). */}
              {sub && sub !== (translationFirst ? tr?.lines[k] || l.text : l.text) && <div className="ly-sub">{sub}</div>}
            </div>
          );
        })}
      </div>
    </div>
  );
}

/** A button that steps once on press and keeps stepping while held. */
function StepButton({ label, onStep, children }: { label: string; onStep: (big: boolean) => void; children: React.ReactNode }) {
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const stop = () => {
    if (timer.current) clearTimeout(timer.current);
    timer.current = null;
  };
  useEffect(() => stop, []);
  return (
    <button
      className="lyrics-toggle lyrics-step"
      aria-label={label}
      title={label}
      onPointerDown={(e) => {
        const big = e.shiftKey;
        onStep(big);
        const again = (wait: number) => {
          timer.current = setTimeout(() => {
            onStep(big);
            again(110);
          }, wait);
        };
        again(400);
      }}
      onPointerUp={stop}
      onPointerLeave={stop}
      onKeyDown={(e) => (e.key === "Enter" || e.key === " ") && (e.preventDefault(), onStep(e.shiftKey))}
    >
      {children}
    </button>
  );
}

type Editing = { what: "words" | "timing" | "singers" | "translation"; lines: string[] };

/** Tap timing or the singers were asked for on Feel: the Lyrics page opens
 *  with them. */
let editNext: "timing" | "singers" | null = null;

/** Which line is on at `t`: the last one started, held until the next. */
export function lineAt(l: LyricsData, t: number): number {
  let i = -1;
  for (let k = 0; k < l.lines.length; k++) {
    if (l.lines[k].start - 0.15 <= t) i = k;
    else break;
  }
  // A line stays up through the pause after it, but not for ever.
  if (i >= 0 && t > l.lines[i].end + 4 && (l.lines[i + 1]?.start ?? Infinity) - t > 1.5) return -1;
  return i;
}

/** The line being sung, small, for the player bar: a song can be followed
 * from any page. Not on Feel or Lyrics, which show the words already;
 * `always` for the menu-bar panel, which has no pages. */
export function NowLyricLine({ fallback, always = false }: { fallback: React.ReactNode; always?: boolean }) {
  const id = useStore((s) => (s.player?.listening ? null : (s.player?.track?.id ?? null)));
  const path = useStore((s) => s.player?.track?.path ?? "");
  const ready = useStore((s) => !!s.prepared[path]);
  const written = useStore((s) => s.lyricsAt[path] ?? 0);
  const shown = useStore((s) => always || (s.view !== "feel" && s.view !== "lyrics"));
  const [lyrics, setLyrics] = useState<LyricsData | null>(null);
  const [line, setLine] = useState(-1);
  useEffect(() => {
    setLyrics(null);
    setLine(-1);
    if (!id || !shown) return;
    let live = true;
    api
      .lyrics(id)
      .then((l) => live && setLyrics(l && l.timing !== "none" && l.lines.length ? l : null))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [id, ready, written, shown]);
  const delay = useRef(0);
  useEffect(() => {
    delay.current = readDelays()[path] ?? 0;
  }, [path, lyrics]);
  useFrame(() => {
    if (!lyrics) return;
    const k = lineAt(lyrics, livePosition() - delay.current);
    if (k !== line) setLine(k);
  });
  if (!lyrics || line < 0) return <>{fallback}</>;
  const tr = lyrics.translation;
  const first = tr && localStorage.getItem(ORIGINAL_KEY) !== "1" ? tr.lines[line] : "";
  const text = first || lyrics.lines[line].text;
  return (
    <span key={line} className="np-lyric" title={text}>
      {text}
    </span>
  );
}

/** The song's words. `page`: the Lyrics page (full size, with its own
 * settings); otherwise the band under the controller on Feel. */
export function Lyrics({ page = false }: { page?: boolean }) {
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
  const [hidden, toggle] = useHidden(HIDE_KEY);
  // Hide is for the band on Feel; the Lyrics page always shows the words.
  const hide = hidden && !page;
  const [settingsOpen, setSettingsOpen] = useState(false);
  useDismiss(settingsOpen, () => setSettingsOpen(false), [".lyrics-page-settings", ".lyrics-settings-toggle"]);
  const [at, setAt] = useState<{ line: number; word: number }>({ line: -1, word: -1 });
  const track = useStore((s) => s.player?.track);
  const cover = coverUrl(track?.cover);
  const title = track?.title ?? "";
  const artist = track?.artist ?? "";
  const [delay, setDelayState] = useState(0);
  useEffect(() => setDelayState(delayOf(path)), [path]);
  const setDelay = (d: number) => {
    const v = Math.round(Math.max(-10, Math.min(10, d)) * 100) / 100;
    const all = readDelays();
    if (v === 0) delete all[path];
    else all[path] = v;
    localStorage.setItem(DELAY_KEY, JSON.stringify(all));
    setDelayState(v);
  };
  // Steps repeat while a button is held, so they add up from the latest.
  const delayNow = useRef(0);
  delayNow.current = delay;
  const nudge = (by: number) => {
    delayNow.current += by;
    setDelay(delayNow.current);
  };

  useEffect(() => {
    setLyrics(null);
    setEditing(null);
  }, [id]);

  // Again once the song map is ready: plain lyrics are lined up with it.
  // Not while they're being edited, which would put the work away: they come
  // when that's done.
  const busy = !!editing;
  useEffect(() => {
    if (!id || busy) return;
    let live = true;
    api
      .lyrics(id)
      .then((l) => live && setLyrics(l))
      .catch(() => {});
    return () => {
      live = false;
    };
  }, [id, ready, written, saved, busy]);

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
    if (!lyrics || hide || editing || lyrics.timing === "none") return;
    const t = livePosition() - delay;
    const line = lineAt(lyrics, t);
    const words = line >= 0 ? lyrics.lines[line].words : [];
    let word = -1;
    for (let k = 0; k < words.length && words[k].start <= t; k++) word = k;
    if (line !== at.line || word !== at.word) setAt({ line, word });
  });

  useEffect(() => {
    if (!page || !lyrics || !editNext) return;
    const what = editNext;
    editNext = null;
    setEditing({ what, lines: lyrics.lines.map((l) => l.text) });
  }, [page, lyrics]);

  const settingsButton = (
    <button className={`lyrics-toggle lyrics-settings-toggle ${settingsOpen ? "on" : ""}`} aria-pressed={settingsOpen} onClick={() => setSettingsOpen(!settingsOpen)} title="Writing, timing and translating lyrics">
      <IconSliders />
      <span>Settings</span>
    </button>
  );
  // On the page, everything sits on the song's blurred cover, with the
  // settings a button away; the band on Feel shows the content alone.
  const shell = (content: React.ReactNode, bar?: React.ReactNode) =>
    page ? (
      <div className="lyrics-page">
        {cover && <div className="lyrics-full-art" style={{ backgroundImage: `url("${cover}")` }} />}
        {track && (
          <div className="lyrics-full-head">
            {cover && <img src={cover} alt="" />}
            <div>
              <div className="lyrics-full-title">{title}</div>
              <div className="lyrics-full-artist">{artist}</div>
            </div>
          </div>
        )}
        {content}
        {bar ?? (
          <div className="lyrics-bar">
            <span />
            <div className="lyrics-tools">{settingsButton}</div>
          </div>
        )}
        {settingsOpen && (
          <div className="lyrics-page-settings">
            <LyricsSettings />
          </div>
        )}
      </div>
    ) : (
      content
    );

  if (!lyrics) {
    if (page && !id) {
      return shell(
        <div className="lyrics-page-msg">
          <h2>Play a song to see its words</h2>
          <p>They light up as they're sung, with a translation under each line if you want one.</p>
          <button className="btn primary" onClick={() => openPicker(true)}>
            Choose a song
          </button>
        </div>,
      );
    }
    if (state !== "waiting" && state !== "noneFound") {
      if (!page) return null;
      return shell(
        state === "off" ? (
          <div className="lyrics-page-msg">
            <h2>This song has no lyrics</h2>
            <p>Turn on “Listen to the singing” and PalmSong writes them down while the song is prepared, on this computer.</p>
            <button className="btn primary" onClick={() => setSettingsOpen(true)}>
              Lyrics settings
            </button>
          </div>
        ) : (
          <div className="lyrics-page-msg">
            <p>Getting the words…</p>
          </div>
        ),
      );
    }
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
    return shell(
      <div className={page ? "lyrics-page-msg" : "lyrics"}>
        <div className="lyrics-wait muted">{text}</div>
        {stage && state === "waiting" && (
          <div className="progress lyrics-progress">
            <div className="progress-fill" style={{ width: `${pct}%` }} />
          </div>
        )}
      </div>,
    );
  }
  if (hide) {
    return (
      <div className="lyrics hidden">
        <HideButton hidden onToggle={toggle} name="Lyrics" title="Show the song's words" />
      </div>
    );
  }
  const tr = lyrics.translation && lyrics.translation.lines.some((x) => x) ? lyrics.translation : null;
  const edit = (what: Editing["what"]) => {
    // These need the room of the Lyrics page.
    if ((what === "timing" || what === "singers") && !page) {
      editNext = what;
      return setState({ view: "lyrics" });
    }
    setEditing({ what, lines: what === "translation" && tr ? [...tr.lines] : lyrics.lines.map((l) => l.text) });
  };
  const save = async () => {
    if (!editing || !id) return;
    try {
      if (editing.what === "translation" && tr) {
        await api.translationSave(id, tr.lang, editing.lines);
        toast("Saved the translation next to the song");
      } else {
        const lines = lyrics.lines.map((l, k) => ({ ...l, text: editing.lines[k].trim() })).filter((l) => l.text);
        await api.lyricsSave(id, lines, lyrics.voices ?? [], !!lyrics.singersSet);
        toast("Saved the lyrics next to the song");
      }
      setEditing(null);
      setSaved(Date.now());
    } catch (e) {
      toast(String(e), "error");
    }
  };
  // What to edit.
  const kinds: { value: Editing["what"]; label: string }[] = [
    { value: "words", label: "Words" },
    { value: "timing", label: "Tap timing" },
    { value: "singers", label: "Singers" },
    ...(tr ? [{ value: "translation" as const, label: "Translation" }] : []),
  ];
  // Lines without times can't be kept in an .lrc: those come first.
  const pickKind = editing && lyrics.timing !== "none" && <Segmented id="lyrics-edit-what" value={editing.what} options={kinds} onChange={edit} />;
  if (editing?.what === "timing" && id) {
    return shell(
      <div className="lyrics editing lyrics-page-edit">
        <TapTiming
          id={id}
          path={path}
          lyrics={lyrics}
          delay={delay}
          startAt={lineAt(lyrics, livePosition() - delay)}
          onDone={(done) => {
            setEditing(null);
            if (!done) return;
            setDelay(0);
            setSaved(Date.now());
          }}
        >
          {pickKind}
        </TapTiming>
      </div>,
    );
  }
  if (editing?.what === "singers" && id) {
    return shell(
      <div className="lyrics editing lyrics-page-edit">
        <SingersEdit
          id={id}
          path={path}
          lyrics={lyrics}
          delay={delay}
          lineNow={() => lineAt(lyrics, livePosition() - delay)}
          onDone={(done) => {
            setEditing(null);
            if (done) setSaved(Date.now());
          }}
        >
          {pickKind}
        </SingersEdit>
      </div>,
    );
  }
  if (editing) {
    return shell(
      <div className={page ? "lyrics editing lyrics-page-edit" : "lyrics editing"}>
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
          {pickKind}
          <span className="faint" style={{ marginRight: "auto", fontSize: 12 }}>
            {editing.what === "words" ? "Empty a line to remove it." : "Kept next to the song."}
          </span>
          <button className="btn small" onClick={() => setEditing(null)}>
            Cancel
          </button>
          <button className="btn small primary" onClick={save} title="Saved as an .lrc file next to the song">
            Save
          </button>
        </div>
      </div>
    );
  }
  if (lyrics.timing === "none") {
    return shell(
      <div className={page ? "lyrics-page-msg" : "lyrics"}>
        <div className="lyrics-wait muted">The words will follow the singing once this song is prepared.</div>
        {page ? (
          <button className="btn" onClick={() => edit("timing")} title={TAP}>
            <IconTap />
            Tap the timing yourself
          </button>
        ) : (
          <HideButton hidden={false} onToggle={toggle} name="Lyrics" title="Hide the words" />
        )}
      </div>,
    );
  }
  const marks = [
    stage === "translate" ? `Translating ${Math.round((work?.progress ?? 0) * 100)}%` : null,
    stage === "singers" ? `Telling the singers apart ${Math.round((work?.progress ?? 0) * 100)}%` : null,
    lyrics.source === "written" ? "Written by PalmSong" : lyrics.source === "file" ? "From the .lrc file" : "From the song's tags",
    lyrics.timing === "aligned" ? "Timed from the singing" : null,
    tr ? (tr.edited ? "Your translation" : "Machine translated") : null,
    lyrics.singersSet ? "Singers set by you" : null,
  ].filter(Boolean);
  const swap = () => {
    localStorage.setItem(ORIGINAL_KEY, originalFirst ? "0" : "1");
    setOriginalFirst(!originalFirst);
  };
  const roll = (big: boolean) => (
    <Roll lyrics={lyrics} tr={tr} at={at} translationFirst={!!tr && !originalFirst} delay={delay} big={big} />
  );
  const tools = (
    <div className="lyrics-tools">
      {tr && (
        <>
          <button className="lyrics-toggle" onClick={swap} title={originalFirst ? "Show the translation large" : "Show the original words large"}>
            <IconSwap />
            <span>{originalFirst ? "Translation first" : "Original first"}</span>
          </button>
          <i className="lyrics-tools-sep" />
        </>
      )}
      <div className={`lyrics-delay ${delay !== 0 ? "moved" : ""}`} title="If the words come too early or too late for this song, move them. Remembered for this song. Shift: a whole second.">
        <StepButton label="Show the words sooner (Shift: a whole second)" onStep={(big) => nudge(big ? -1 : -STEP)}>
          <IconMinus />
        </StepButton>
        {delay === 0 ? (
          <span className="lyrics-delay-value">
            <IconClock />
            Timing
          </span>
        ) : (
          <button className="lyrics-delay-value" onClick={() => setDelay(0)} title="Back to no change">
            {`${delay > 0 ? "+" : "−"}${Math.abs(delay).toFixed(2)} s`}
            <IconX className="lyrics-delay-x" />
          </button>
        )}
        <StepButton label="Show the words later (Shift: a whole second)" onStep={(big) => nudge(big ? 1 : STEP)}>
          <IconPlus />
        </StepButton>
      </div>
      <i className="lyrics-tools-sep" />
      <button className="lyrics-toggle" onClick={() => edit("words")} title="Fix the words, their timing or who sings them">
        <IconPencil />
        <span>Edit</span>
      </button>
      {page ? (
        <>
          <button className="lyrics-toggle" onClick={() => edit("timing")} title={TAP}>
            <IconTap />
            <span>Tap timing</span>
          </button>
          <button className="lyrics-toggle" onClick={() => track && shareLyric(track)} title="Put a line on the cover, as a picture or a short video">
            <IconShare />
            <span>Share</span>
          </button>
          {settingsButton}
        </>
      ) : (
        <>
          <HideButton hidden={false} onToggle={toggle} name="Lyrics" title={lyrics.timing === "aligned" ? "Timed from the singing. Hide the words" : "Hide the words"} />
          <button className="lyrics-toggle" onClick={() => setState({ view: "lyrics" })} title="Open the Lyrics page">
            <IconExpand />
            <span>Expand</span>
          </button>
        </>
      )}
    </div>
  );
  const bar = (
    <div className="lyrics-bar">
      <span className="lyrics-by" title="Made by PalmSong on this computer; some words may be wrong">
        {marks.join(" · ")}
      </span>
      <Singers lyrics={lyrics} onEdit={() => edit("singers")} />
      {tools}
    </div>
  );
  if (page) return shell(roll(true), bar);
  return (
    <div className={`lyrics ${tr ? "translated" : ""} ${delay !== 0 ? "nudged" : ""}`}>
      {roll(false)}
      {bar}
    </div>
  );
}
