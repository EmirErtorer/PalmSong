// The song's lines in a column that rolls, the one being sung in the middle. Scrolling looks
// around in them; the way back is a button, a click on a line, or scrolling back to the sung one.
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { api } from "../../lib/api";
import type { Lyrics } from "../../lib/types";
import { useText } from "../../lib/text";
import { IconChevron } from "../Icons";
import { singerClass } from "./SingersEdit";
import { tx } from "../../i18n";

/** Text goes down to this much of its full size to keep lines on one row;
 *  longer ones take two. Larger lyrics (the Text settings) never shrink. */
const SMALLEST = 0.7;

/** Words whose first letter is from a script that runs from right to left, such as Arabic. */
const RUNS_LEFT = /^\P{L}*[\u0590-\u08ff\ufb1d-\ufefc]/u;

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
 *  translation under it. Click a line to go there, scroll to look around. */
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
  const [looking, setLooking] = useState(false);
  const free = useRef(0);
  const back = useRef(() => {});
  const [, setMoved] = useState(0);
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
  }, [focus, big, translationFirst, lyrics, tr, fit, text, looking]);

  // Looking around: the column stays where it was scrolled to, while `y` goes on following the
  // song. Moved without React, as it happens on every step of the wheel.
  const follow = useRef(y);
  follow.current = y;
  const dragged = useRef(false);
  const above = y > free.current;
  useEffect(() => {
    const el = box.current;
    if (!el) return;
    let on = false;
    let rest: ReturnType<typeof setTimeout> | undefined;
    const middle = (k: number) => {
      const line = track.current?.children[k] as HTMLElement | undefined;
      return line ? el.clientHeight * (big ? 0.42 : 0.5) - (line.offsetTop + line.offsetHeight / 2) : 0;
    };
    const move = (by: number, step: boolean) => {
      const t = track.current;
      if (!t || !by) return;
      if (!on) {
        // From where it is on the screen, which may be halfway to the next line.
        free.current = new DOMMatrix(getComputedStyle(t).transform).m42;
        on = true;
        setLooking(true);
      }
      free.current = Math.max(middle(t.children.length - 1), Math.min(middle(0), free.current - by));
      t.style.transition = step ? "transform 0.16s ease-out" : "none";
      t.style.transform = `translateY(${free.current}px)`;
      setMoved((n) => n + 1);
      clearTimeout(rest);
      // Come to rest on the sung line: follow it again.
      rest = setTimeout(() => {
        if (Math.abs(free.current - follow.current) < 26) back.current();
      }, 350);
    };
    back.current = () => {
      on = false;
      clearTimeout(rest);
      if (track.current) track.current.style.transition = "";
      setLooking(false);
    };
    const wheel = (e: WheelEvent) => {
      if (e.ctrlKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
      e.preventDefault();
      const px = e.deltaY * (e.deltaMode === 1 ? 32 : e.deltaMode === 2 ? el.clientHeight : 1);
      // A mouse wheel goes in big steps, a trackpad in small ones.
      move(px, e.deltaMode !== 0 || Math.abs(px) >= 60);
    };
    let finger: number | null = null;
    const down = (e: PointerEvent) => {
      dragged.current = false;
      if (e.pointerType === "touch") finger = e.clientY;
    };
    const drag = (e: PointerEvent) => {
      if (finger == null || e.pointerType !== "touch") return;
      if (!dragged.current && Math.abs(e.clientY - finger) < 6) return;
      dragged.current = true;
      move(finger - e.clientY, false);
      finger = e.clientY;
    };
    const up = () => (finger = null);
    el.addEventListener("wheel", wheel, { passive: false });
    el.addEventListener("pointerdown", down);
    window.addEventListener("pointermove", drag);
    window.addEventListener("pointerup", up);
    window.addEventListener("pointercancel", up);
    return () => {
      clearTimeout(rest);
      el.removeEventListener("wheel", wheel);
      el.removeEventListener("pointerdown", down);
      window.removeEventListener("pointermove", drag);
      window.removeEventListener("pointerup", up);
      window.removeEventListener("pointercancel", up);
    };
  }, [big]);
  const other = (k: number) => (translationFirst ? lyrics.lines[k].text : tr?.lines[k]);
  return (
    <>
      <div className={`lyrics-roll ${big ? "big" : ""} ${looking ? "looking" : ""}`} ref={box}>
        <div className="lyrics-track" ref={track} style={{ transform: `translateY(${looking ? free.current : y}px)`, "--fit": fit } as React.CSSProperties}>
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
                dir={RUNS_LEFT.test((translationFirst && tr?.lines[k]) || l.text) ? "rtl" : "ltr"}
                className={`ly-line d${dist} ${on ? "on" : k < at.line ? "past" : ""} ${singerClass(l.voice)}`}
                onClick={() => {
                  if (dragged.current) return;
                  api.seek(Math.max(0, l.start + delay - 0.2)).catch(() => {});
                  back.current();
                }}
                title={tx("Go to this line")}
              >
                <div className="ly-main">{main}</div>
                {/* Hidden when it says the same as the big line (a line left untranslated). */}
                {sub && sub !== (translationFirst ? tr?.lines[k] || l.text : l.text) && <div className="ly-sub">{sub}</div>}
              </div>
            );
          })}
        </div>
      </div>
      {looking && (
        <button className={`lyrics-back ${big ? "big" : ""} ${above ? "up" : ""}`} onClick={() => back.current()} title={tx("Back to the song: follow the words again")} aria-label={tx("Back to the song")}>
          <IconChevron />
          <span>{tx("Back to the song")}</span>
        </button>
      )}
    </>
  );
}
