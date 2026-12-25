// Scrollbars grow when the pointer comes near, so they're easy to grab (styles/scrollbars.css).
import { rtl } from "../i18n";

/** How near to the edge, in px. */
const NEAR = 44;

let near: Element | null = null;

/** The innermost thing around `el` with a scrollbar at its side. */
function scroller(el: Element | null): Element | null {
  while (el && !(el.scrollHeight > el.clientHeight && /auto|scroll/.test(getComputedStyle(el).overflowY))) el = el.parentElement;
  return el;
}

export function followScrollbars() {
  window.addEventListener(
    "pointermove",
    (e) => {
      // While something is held, the bar that's being dragged stays as it is.
      if (e.buttons) return;
      const list = scroller(e.target instanceof Element ? e.target : null);
      const r = list?.getBoundingClientRect();
      // The bar is on the left where the page runs from right to left.
      const now = r && (rtl ? e.clientX - r.left : r.right - e.clientX) < NEAR ? list : null;
      if (now === near) return;
      near?.classList.remove("near-bar");
      now?.classList.add("near-bar");
      near = now;
    },
    { passive: true },
  );
}
