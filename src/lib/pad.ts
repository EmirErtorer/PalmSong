// PalmSong with the controller: a highlight that moves to the nearest thing to press in the
// direction of the D-pad or the left stick. The buttons come from the app as presses
// (src-tauri/src/remote.rs); the right stick scrolls.
import { on } from "./api";
import { onFrame } from "./frames";
import { areaOf, at, begin, choices, hide, inSight, layer, leavePage, list, pageIsIn, put, rowOf, scroller, settle, settleSoon, shown } from "./highlight";
import { getState, meters, setState, type ViewId } from "./store";
import { followTouch } from "./touch";
import type { Pad } from "./types";

/** The pages, in the order of the sidebar. */
const PAGES: ViewId[] = ["feel", "lyrics", "library", "playlists", "game", "controller", "settings"];

/** Pixels a second, with the right stick all the way. */
const SCROLL = 1400;

type Way = "up" | "down" | "left" | "right";

/** How far `b` is from `a` that way, or null if it's not that way. Beside the line counts more. */
function distance(a: DOMRect, b: DOMRect, way: Way): { far: number; aside: number } | null {
  const upDown = way === "up" || way === "down";
  const gap = { up: a.top - b.bottom, down: b.top - a.bottom, left: a.left - b.right, right: b.left - a.right }[way];
  const centre = {
    up: a.top + a.height / 2 - (b.top + b.height / 2),
    down: b.top + b.height / 2 - (a.top + a.height / 2),
    left: a.left + a.width / 2 - (b.left + b.width / 2),
    right: b.left + b.width / 2 - (a.left + a.width / 2),
  }[way];
  if (centre <= 1 || gap < -0.5 * Math.min(upDown ? a.height : a.width, upDown ? b.height : b.width)) return null;
  const aside = upDown ? Math.max(0, b.left - a.right, a.left - b.right) : Math.max(0, b.top - a.bottom, a.top - b.bottom);
  const off = upDown ? Math.abs(a.left + a.width / 2 - b.left - b.width / 2) : Math.abs(a.top + a.height / 2 - b.top - b.height / 2);
  return { far: Math.max(0, gap) + 2 * aside + 0.1 * off, aside };
}

function nearest(from: DOMRect, list: HTMLElement[], way: Way, straight = false): HTMLElement | null {
  let best: HTMLElement | null = null;
  let least = Infinity;
  for (const el of list) {
    const d = distance(from, areaOf(el), way);
    if (d && d.far < least && !(straight && d.aside > 0)) [best, least] = [el, d.far];
  }
  return best;
}

/** What's next that way. */
function next(root: HTMLElement, from: HTMLElement, way: Way): HTMLElement | null {
  const all = choices(root).filter((el) => el !== from);
  const row = rowOf(from);
  const upDown = way === "up" || way === "down";
  if (!upDown) {
    // Sideways goes through the buttons on a row, then off it.
    const own = row ?? from;
    const inside = all.filter((el) => own.contains(el) && el !== own);
    const r = from.getBoundingClientRect();
    const start = row ? r : new DOMRect(r.left, r.top, 0, r.height);
    const there = row || way === "right" ? nearest(start, inside, way) : null;
    if (there) return there;
    if (row && way === "left") return row;
  }
  const own = row ?? from;
  const a = areaOf(own);
  const others = all.filter((el) => !own.contains(el) && !rowOf(el));
  // First in the same list, also what's scrolled out of it, then whatever is in sight.
  const list = scroller(own);
  const same = others.filter((el) => scroller(el) === list);
  const rest = others.filter((el) => scroller(el) !== list && inSight(el));
  return nearest(a, same, way, !upDown) ?? nearest(a, rest, way, true) ?? nearest(a, rest, way) ?? (upDown ? null : nearest(a, same, way));
}

function key(el: Element, name: string) {
  el.dispatchEvent(new KeyboardEvent("keydown", { key: name, code: name, bubbles: true, cancelable: true }));
}

/** Left and right on a slider change it. */
function slide(el: HTMLElement, way: Way): boolean {
  if (way !== "left" && way !== "right") return false;
  if (el.getAttribute("role") === "slider") {
    key(el, way === "left" ? "ArrowLeft" : "ArrowRight");
    return true;
  }
  if (!(el instanceof HTMLInputElement) || el.type !== "range") return false;
  const step = (Number(el.max) - Number(el.min)) / 20;
  const to = Number(el.value) + (way === "left" ? -step : step);
  // React only notices a change made past its own setter.
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(el, String(to));
  el.dispatchEvent(new Event("input", { bubbles: true }));
  return true;
}

function choose(el: HTMLElement) {
  if (el.dataset.pad === "row") el.dispatchEvent(new MouseEvent("dblclick", { bubbles: true }));
  else if (el.matches('textarea, select, input:not([type="checkbox"], [type="radio"], [type="range"])')) el.focus();
  else el.click();
}

/** The menu a right click opens. */
function menu(el: HTMLElement) {
  const r = (rowOf(el) ?? el).getBoundingClientRect();
  const [clientX, clientY] = [r.left + Math.min(r.width / 2, 260), r.top + r.height / 2];
  el.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, cancelable: true, clientX, clientY }));
}

function back() {
  const root = layer();
  if (!root.matches(".app")) {
    const typing = document.activeElement;
    return key(typing && root.contains(typing) ? typing : (root.querySelector("input, button") ?? root), "Escape");
  }
  const up = root.querySelector<HTMLElement>(".back-btn");
  if (up) return up.click();
  put(root.querySelector<HTMLElement>(".nav-item.active"));
}

function turnPage(by: number) {
  if (!layer().matches(".app")) return;
  const i = PAGES.indexOf(getState().view);
  const view = PAGES[(i + by + PAGES.length) % PAGES.length];
  leavePage();
  setState({ view });
  begin(view);
}

function press(b: Pad) {
  // The welcome has its own use for the buttons.
  if (getState().settings?.welcomed === false) return;
  if (b === "l2" || b === "r2") return turnPage(b === "l2" ? -1 : 1);
  if (b === "options") {
    if (layer().matches(".app, .queue-panel")) setState({ queueOpen: !getState().queueOpen });
    return settleSoon();
  }
  if (b === "circle") {
    back();
    return settleSoon();
  }
  // A page that's still coming in gets it in a moment.
  if (!pageIsIn()) return;
  // The first press only shows where it is.
  const hidden = !shown;
  const moved = settle();
  if (hidden) put(at);
  if (hidden || moved || !at) return;
  if (b === "cross") {
    choose(at);
    settleSoon();
  } else if (b === "triangle") {
    menu(at);
    settleSoon();
  } else if (b === "up" || b === "down" || b === "left" || b === "right") {
    if (slide(at, b)) return;
    const to = next(layer(), at, b);
    if (to) put(to);
  }
}

/** Follow the controller. Returns a function that stops it. */
export function followPad(): () => void {
  const un = on.pad(press);
  const touch = followTouch({ press, turnPage });
  const scroll = onFrame((dt) => {
    const y = meters.raw.sticks?.[3] ?? 0;
    if (Math.abs(y) < 0.2 || !document.hasFocus() || getState().playing || !getState().settings?.controllerRemote) return;
    list().scrollTop -= Math.sign(y) * ((Math.abs(y) - 0.2) / 0.8) ** 2 * SCROLL * dt;
  });
  const mouse = (e: PointerEvent) => {
    if (!shown || (e.type === "pointermove" && Math.abs(e.movementX) + Math.abs(e.movementY) < 3)) return;
    hide();
  };
  addEventListener("pointermove", mouse, { passive: true });
  addEventListener("pointerdown", mouse, { passive: true });
  return () => {
    un.then((f) => f());
    touch();
    scroll();
    removeEventListener("pointermove", mouse);
    removeEventListener("pointerdown", mouse);
  };
}

if (import.meta.env.DEV) Object.assign(window, { padPress: press });
