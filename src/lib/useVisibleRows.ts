// Long lists only draw what's on screen.
import { useLayoutEffect, useState, type RefObject } from "react";

/** The rows of a long list that are on screen, plus `more` either side: [first, end). Follows
 *  the nearest scrolling parent. Rows are all `height` tall; 0 means it isn't known yet. */
export function useVisibleRows(body: RefObject<HTMLElement | null>, count: number, height: number, more = 12): [number, number] {
  const [win, setWin] = useState<[number, number]>([0, Math.min(count, 60)]);
  useLayoutEffect(() => {
    const el = body.current;
    if (!el || !height) return;
    let scroller: HTMLElement | null = el.parentElement;
    while (scroller && !/(auto|scroll)/.test(getComputedStyle(scroller).overflowY)) scroller = scroller.parentElement;
    const target: HTMLElement | Window = scroller ?? window;
    const update = () => {
      const r = el.getBoundingClientRect();
      const view = scroller ? scroller.getBoundingClientRect() : { top: 0, height: window.innerHeight };
      const from = view.top - r.top;
      const first = Math.max(0, Math.floor(from / height) - more);
      const end = Math.min(count, Math.ceil((from + view.height) / height) + more);
      setWin((w) => (w[0] === first && w[1] === end ? w : [first, Math.max(first, end)]));
    };
    update();
    target.addEventListener("scroll", update, { passive: true });
    window.addEventListener("resize", update);
    return () => {
      target.removeEventListener("scroll", update);
      window.removeEventListener("resize", update);
    };
  }, [body, count, height, more]);
  return win;
}
