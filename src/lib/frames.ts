// One animation loop for the whole page. It sleeps when nothing moves, so a still page costs
// nothing: it runs while a song plays and for a few seconds after anything happens.
import { useEffect, useRef } from "react";

type Frame = (dt: number, now: number) => void;

/** How long it goes on after the last thing that happened (s): the longest trail on a page, the
 *  meters' history, runs out in five. */
const LINGER = 6000;

/** What needs every frame, and what only needs them while something moves. */
const always = new Set<Frame>();
const moving = new Set<Frame>();

let raf = 0;
let last = 0;
let until = 0;
let playing = () => false;
let unopened = false;

/** Something happened: draw for a while. */
export function wake() {
  until = performance.now() + LINGER;
  run();
}

function run() {
  if (raf || unopened || document.hidden || !(always.size || moving.size)) return;
  last = performance.now();
  raf = requestAnimationFrame(loop);
}

function loop(now: number) {
  const dt = Math.min(0.1, Math.max(0, now - last) / 1000);
  last = now;
  const awake = now < until || playing();
  try {
    if (awake) for (const f of moving) f(dt, now);
    for (const f of always) f(dt, now);
  } finally {
    // Only now: a `wake` from one of them must not start a second loop beside this one.
    raf = 0;
  }
  if (now < until || awake || always.size) raf = requestAnimationFrame(loop);
}

/** Call `f` every frame while something moves; returns a function that stops it. */
export function onFrame(f: Frame, every = false): () => void {
  const set = every ? always : moving;
  set.add(f);
  wake();
  return () => {
    set.delete(f);
  };
}

/** Calls `f(dt)` every frame while mounted and something moves, or with `every` all the time. */
export function useFrame(f: Frame, every = false) {
  const ref = useRef(f);
  ref.current = f;
  useEffect(() => onFrame((dt, now) => ref.current(dt, now), every), [every]);
  // What's drawn may have changed with it.
  useEffect(wake);
}

/** For a window that starts hidden: nothing is drawn until it's first opened. Windows only tells a
 *  page that it's hidden once it has been seen. */
export function restUntilOpened() {
  unopened = true;
  window.addEventListener(
    "focus",
    () => {
      unopened = false;
      wake();
    },
    { once: true },
  );
}

/** Starts the loop's own watch. `isPlaying` keeps it going. */
export function startFrames(isPlaying: () => boolean) {
  playing = isPlaying;
  for (const e of ["pointerdown", "pointerup", "keydown", "wheel", "resize", "focus"]) window.addEventListener(e, wake, { passive: true });
  document.addEventListener("visibilitychange", () => {
    // A frame asked for before it was hidden may never come.
    cancelAnimationFrame(raf);
    raf = 0;
    wake();
  });
}
