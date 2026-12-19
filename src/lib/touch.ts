// One finger on the controller's touchpad: it scrolls the list the highlight is in and takes the
// highlight along. What the fingers do is found out in src-tauri/src/touchpad.rs.
import { api, on } from "./api";
import { onFrame, wake } from "./frames";
import { areaOf, at, choices, first, inSight, layer, list, mark, pageIsIn, put, rowOf, scroller, settle, shown } from "./highlight";
import { getState } from "./store";
import type { Pad, Touch } from "./types";

// ---- What to adjust after trying it on a controller ----

/** Pixels for a millimetre on the touchpad. A song row is 48 high, so it takes 4 mm. */
const SPEED = 12;
/** A flick loses most of its speed in this time (seconds), and ends when it's slower than this
 *  (pixels a second). */
const ROLL = 0.35;
const ROLL_END = 60;
const ROLL_MOST = 4500;
/** The least time between two ticks (ms): faster rows pass without one. */
const TICK_GAP = 80;
/** How strong a tick is when rows pass slowly and quickly (the strength of 1 is in
 *  crates/engine/src/tick.rs). */
const TICK_SLOW = 1;
const TICK_FAST = 0.45;

/** Pixels still to go, and how fast it rolls after a flick. */
let left = 0;
let rolling = 0;
let ticked = 0;
/** Where the finger is in the list (pixels from the top of everything in it, and from the left
 *  of the window), and what that put the highlight on. */
let finger: { in: HTMLElement; y: number; x: number; on: HTMLElement } | null = null;

function tick() {
  const gap = performance.now() - ticked;
  if (gap < TICK_GAP) return;
  ticked += gap;
  const slow = Math.min(1, (gap - TICK_GAP) / 200);
  api.tick(TICK_FAST + (TICK_SLOW - TICK_FAST) * slow).catch(() => {});
}

/** Moves down by `d` pixels. False when there's nothing further. */
function move(d: number): boolean {
  if (!pageIsIn()) return false;
  if (!shown || !at) {
    settle();
    if (!shown) put(at);
  } else if (settle()) return true;
  // From the sidebar or the player it goes to the page.
  if (at && layer().matches(".app") && !at.closest(".view")) put(first(layer()));
  if (!at) return false;
  const box = list();
  const s = box.getBoundingClientRect();
  if (finger?.in !== box || finger.on !== at) {
    const r = at.getBoundingClientRect();
    finger = { in: box, y: r.top + r.height / 2 - s.top + box.scrollTop, x: r.left + r.width / 2, on: at };
  }
  const from = finger.y;
  finger.y = Math.max(0, Math.min(box.scrollHeight, from + d));
  // The highlight goes to the middle of the list, then the list moves under it.
  const past = finger.y - box.scrollTop - s.height / 2;
  if (d > 0 && past > 0) box.scrollTop += Math.min(d, past);
  else if (d < 0 && past < 0) box.scrollTop += Math.max(d, past);
  const to = under(box, finger.y - box.scrollTop + s.top, finger.x);
  if (to && to !== at) {
    mark(to);
    finger.on = to;
    tick();
  }
  return finger.y !== from;
}

/** What's at this height, or the closest to it. */
function under(box: HTMLElement, y: number, x: number): HTMLElement | null {
  let best: HTMLElement | null = null;
  let least = Infinity;
  for (const el of choices(box)) {
    if (rowOf(el) || (scroller(el) !== box && !inSight(el))) continue;
    const r = areaOf(el);
    const away = Math.max(0, r.top - y, y - r.bottom) + 0.15 * Math.max(0, r.left - x, x - r.right);
    if (away < least) [best, least] = [el, away];
  }
  return best;
}

let told = (_: Touch) => {};

/** Follow the touchpad. Returns a function that stops it. */
export function followTouch(pad: { press: (b: Pad) => void; turnPage: (by: number) => void }): () => void {
  told = (t) => {
    if (getState().settings?.welcomed === false) return;
    const speed = getState().settings?.touchpadLikePhone ? -SPEED : SPEED;
    if (t.is === "scroll") left += t.by * speed;
    else if (t.is === "flick") rolling = Math.max(-ROLL_MOST, Math.min(ROLL_MOST, t.by * speed));
    else {
      left = rolling = 0;
      if (t.is === "land") api.tick(0).catch(() => {});
      else if (t.is === "page") pad.turnPage(t.by);
      else pad.press("cross");
    }
    wake();
  };
  const un = on.touch(told);
  const roll = onFrame((dt) => {
    if (rolling) {
      left += rolling * dt;
      rolling *= Math.exp(-dt / ROLL);
      if (Math.abs(rolling) < ROLL_END) rolling = 0;
      wake();
    }
    if (!left) return;
    const d = left;
    left = 0;
    if (!move(d)) rolling = 0;
  });
  return () => {
    un.then((f) => f());
    roll();
  };
}

if (import.meta.env.DEV) Object.assign(window, { touchPad: (t: Touch) => told(t) });
