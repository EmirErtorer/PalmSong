// When the card that asks for support shows by itself: after enough music, on another day than the
// first, as a song ends or pauses. Twice at most, and never again once it's answered.
import { getState, setState, songPlaying, subscribe } from "./store";

const KEY = "palmsong.support";
/** Music heard before it asks, and more of it before it asks a second time (s). */
const FIRST = 60 * 60;
const AGAIN = 10 * 60 * 60;
const TICK = 15;
/** Longest gap that still counts as listening: timers run slowly behind other windows (s). */
const GAP = 5 * 60;
/** After an error, a while without asking (ms). */
const CALM = 60_000;

export interface Asked {
  /** The first day with music. */
  since: string;
  /** Music heard, in seconds. */
  heard: number;
  /** How often it has asked, and what had been heard then. */
  times: number;
  at: number;
  /** Answered for good. */
  done: boolean;
}

const today = () => new Date().toDateString();
const NONE: Asked = { since: "", heard: 0, times: 0, at: 0, done: false };

export function asked(): Asked {
  try {
    return { ...NONE, ...JSON.parse(localStorage.getItem(KEY) ?? "{}") };
  } catch {
    return NONE;
  }
}

function remember(patch: Partial<Asked>) {
  localStorage.setItem(KEY, JSON.stringify({ ...asked(), ...patch }));
}

/** Whether it's time to ask, on this day. */
export function due(a: Asked, day: string) {
  if (a.done || a.times >= 2 || !a.since || a.since === day) return false;
  return a.heard >= (a.times ? a.at + AGAIN : FIRST);
}

const hearing = () => songPlaying(getState().player) || !!getState().other?.playing;

/** Nothing is open, running or being got ready that it would get in the way of. */
function calm(errorAt: number) {
  const s = getState();
  return !(
    document.hidden ||
    s.support ||
    s.playing ||
    s.view === "game" ||
    s.settings?.welcomed === false ||
    s.askFlash ||
    s.confirm ||
    s.picker ||
    s.scan ||
    s.prepare?.active ||
    s.player?.song_building ||
    s.model?.downloading ||
    s.lyricsModel?.downloading ||
    performance.now() - errorAt < CALM ||
    document.querySelector(".sheet-backdrop, .confirm-backdrop, .queue-panel, .menu")
  );
}

/** Counts the music heard and asks when the time comes. Returns the stop. */
export function startAsking() {
  let last = Date.now();
  const count = () => {
    const now = Date.now();
    const gone = (now - last) / 1000;
    last = now;
    if (!hearing() || gone > GAP) return;
    const a = asked();
    if (!a.done && a.times < 2) remember({ since: a.since || today(), heard: a.heard + gone });
  };
  const timer = setInterval(count, TICK * 1000);

  let was = { on: false, song: "" };
  let errorAt = -CALM;
  const stop = subscribe(() => {
    const s = getState();
    if (s.toasts.some((t) => t.kind === "error")) errorAt = performance.now();
    const is = { on: hearing(), song: s.player?.track?.id ?? s.other?.title ?? "" };
    if (is.on === was.on && is.song === was.song) return;
    // A song ended or paused, or gave way to the next.
    const rest = was.on;
    was = is;
    if (!rest || !due(asked(), today()) || !calm(errorAt)) return;
    const a = asked();
    remember({ times: a.times + 1, at: a.heard });
    setState({ support: a.times ? "last" : "first" });
  });
  return () => {
    clearInterval(timer);
    stop();
  };
}

/** Closes the card. `forGood`: it never asks by itself again. */
export function answerSupport(forGood: boolean) {
  if (forGood) remember({ done: true });
  setState({ support: null });
}
