// The song's lines in a column that rolls, the one being sung in the middle.
import { useLayoutEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import type { Lyrics } from "../../lib/types";
import { useText } from "../../lib/text";
import { singerClass } from "./SingersEdit";

/** Text goes down to this much of its full size to keep lines on one row;
 *  longer ones take two. Larger lyrics (the Text settings) never shrink. */
const SMALLEST = 0.7;

/** How much of its full size the text gets so lines stay on one row: the same for every line,
 *  from the longest one that can. */
function fitOf(box: HTMLElement, track: HTMLElement, texts: string[], size: number): number {
  if (size > 1) return 1;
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

/** All the lines in a column that rolls, the one being sung in the middle, each with its
 *  translation under it. Click a line to go there. */
export function Roll({
  lyrics,
  tr,
  at,
  translationFirst,
  delay,
  big,
}: {
  lyrics: Lyrics;
  tr: Lyrics["translation"] | null;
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
  const text = useText();
  useLayoutEffect(() => {
    if (!box.current || !track.current) return;
    const texts = lyrics.lines.map((l, k) => (translationFirst && tr?.lines[k]) || l.text);
    const measure = () => box.current && track.current && setFit(fitOf(box.current, track.current, texts, text.lyrics));
    measure();
    const ro = new ResizeObserver(measure);
    ro.observe(box.current);
    return () => ro.disconnect();
  }, [lyrics, tr, translationFirst, big, text]);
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
  }, [focus, big, translationFirst, lyrics, tr, fit, text]);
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
