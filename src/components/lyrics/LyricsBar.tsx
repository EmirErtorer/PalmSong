// The row under the words: where they come from, who sings, and the tools.
import { useEffect, useRef, type ReactNode } from "react";
import { setState, useStore } from "../../lib/store";
import { TOGETHER, type Lyrics } from "../../lib/types";
import { HideButton } from "../Controls";
import { IconClock, IconExpand, IconMinus, IconPencil, IconPlus, IconShare, IconSwap, IconTap, IconX } from "../Icons";
import { shareLyric } from "../ShareCard";
import type { Editor } from "./Lyrics";
import { singerClass } from "./SingersEdit";
import { percent, tx, txn } from "../../i18n";

export const TAP = tx("Lyrics out of time? Press Space as each line starts");
/** One press moves the words by this much (s). */
const STEP = 0.25;

/** Who sings, each in their colour: names when the lyrics give them, else "Two voices". Nothing
 *  for one singer. A click corrects it. */
function Singers({ lyrics, onEdit }: { lyrics: Lyrics; onEdit: () => void }) {
  const used = [...new Set(lyrics.lines.map((l) => l.voice).filter((v): v is number => v != null))].sort((a, b) => a - b);
  if (used.length < 2) return null;
  const names = lyrics.voices ?? [];
  const named = names.some((n) => n);
  const count = used.filter((v) => v !== TOGETHER).length;
  return (
    <button className="lyrics-singers" onClick={onEdit} title={tx("Each line in the colour of who sings it. Click to change who sings what")}>
      {used.map((v) => (
        <span key={v} className={`singer-tag ${singerClass(v)}`}>
          <i />
          {named && <span>{v === TOGETHER ? tx("Together") : names[v] || tx("Singer {n}", { n: v + 1 })}</span>}
        </span>
      ))}
      {!named && <span>{count < 3 ? tx("Two voices") : txn(count, "{n} voice", "{n} voices")}</span>}
    </button>
  );
}

/** A button that steps once on press and keeps stepping while held. */
function StepButton({ label, onStep, children }: { label: string; onStep: (big: boolean) => void; children: ReactNode }) {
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

/** Moves the words of this song earlier or later. */
function Delay({ delay, setDelay }: { delay: number; setDelay: (d: number) => void }) {
  // Steps repeat while a button is held, so they add up from the latest.
  const now = useRef(0);
  now.current = delay;
  const nudge = (by: number) => setDelay((now.current += by));
  return (
    <div className={`lyrics-delay ${delay !== 0 ? "moved" : ""}`} title={tx("Shift lyrics earlier or later. Hold Shift for 1 s steps.")}>
      <StepButton label={tx("Show the words sooner (Shift: a whole second)")} onStep={(big) => nudge(big ? -1 : -STEP)}>
        <IconMinus />
      </StepButton>
      {delay === 0 ? (
        <span className="lyrics-delay-value">
          <IconClock />{tx("Timing")}</span>
      ) : (
        <button className="lyrics-delay-value" onClick={() => setDelay(0)} title={tx("Back to no change")}>
          {`${delay > 0 ? "+" : "−"}${Math.abs(delay).toFixed(2)} s`}
          <IconX className="lyrics-delay-x" />
        </button>
      )}
      <StepButton label={tx("Show the words later (Shift: a whole second)")} onStep={(big) => nudge(big ? 1 : STEP)}>
        <IconPlus />
      </StepButton>
    </div>
  );
}

/** Where the words come from, and what's being done to them. */
function Origin({ lyrics, path }: { lyrics: Lyrics; path: string }) {
  const work = useStore((s) => s.songProgress[path]);
  const pct = Math.round((work?.progress ?? 0) * 100);
  const from = { written: tx("Written by PalmSong"), file: tx("From the .lrc file"), tags: tx("From the song's tags") };
  const tr = lyrics.translation;
  const marks = [
    work?.stage === "translate" && tx("Translating {done}", { done: percent(pct / 100) }),
    work?.stage === "singers" && tx("Telling the singers apart {done}", { done: percent(pct / 100) }),
    from[lyrics.source],
    lyrics.timing === "aligned" && tx("Timed from the singing"),
    lyrics.timing === "guessed" && tx("Roughly timed"),
    tr && (tr.edited ? tx("Your translation") : tx("Machine translated")),
    lyrics.singersSet && tx("Singers set by you"),
  ].filter(Boolean);
  return (
    <span className="lyrics-by" title={tx("Made by PalmSong on this computer; some words may be wrong")}>
      {marks.join(" · ")}
    </span>
  );
}

export function LyricsBar(props: {
  lyrics: Lyrics;
  path: string;
  delay: number;
  setDelay: (d: number) => void;
  /** With a translation: do the original words lead, and the switch. */
  original: boolean;
  onSwap: () => void;
  onEdit: (what: Editor) => void;
  onHide: () => void;
  /** On the Lyrics page, which has room for every tool. */
  page: boolean;
  /** The button for the lyrics settings. */
  settings: ReactNode;
}) {
  const { lyrics, path, delay, setDelay, original, onSwap, onEdit, onHide, page, settings } = props;
  const track = useStore((s) => s.player?.track);
  return (
    <div className="lyrics-bar">
      <Origin lyrics={lyrics} path={path} />
      <Singers lyrics={lyrics} onEdit={() => onEdit("singers")} />
      <div className="lyrics-tools">
        {lyrics.translation && (
          <>
            <button className="lyrics-toggle" onClick={onSwap} title={original ? tx("Show the translation large") : tx("Show the original words large")}>
              <IconSwap />
              <span>{original ? tx("Translation first") : tx("Original first")}</span>
            </button>
            <i className="lyrics-tools-sep" />
          </>
        )}
        <Delay delay={delay} setDelay={setDelay} />
        <i className="lyrics-tools-sep" />
        <button className="lyrics-toggle" onClick={() => onEdit("words")} title={tx("Fix the words, their timing or who sings them")}>
          <IconPencil />
          <span>{tx("Edit")}</span>
        </button>
        {page && (
          <button className="lyrics-toggle" onClick={() => onEdit("timing")} title={TAP}>
            <IconTap />
            <span>{tx("Tap timing")}</span>
          </button>
        )}
        <button className="lyrics-toggle" onClick={() => track && shareLyric(track)} title={tx("Share a lyric: put a line on the cover, as a picture or a short video")}>
          <IconShare />
          <span>{tx("Share")}</span>
        </button>
        {settings}
        {!page && (
          <>
            <i className="lyrics-tools-sep" />
            <HideButton hidden={false} onToggle={onHide} name={tx("Lyrics")} title={lyrics.timing === "aligned" ? tx("Timed from the singing. Hide the words") : tx("Hide the words")} />
            <button className="lyrics-toggle" onClick={() => setState({ view: "lyrics" })} title={tx("Open the Lyrics page")}>
              <IconExpand />
              <span>{tx("Expand")}</span>
            </button>
          </>
        )}
      </div>
    </div>
  );
}
