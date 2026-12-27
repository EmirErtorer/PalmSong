// App-wide state. Slow data (status, library, settings) is in a small subscribable store; meters
// are in a plain object that frame loops read, so 120 updates a second never re-render React.
import { useSyncExternalStore } from "react";
import { api, on, type Status } from "./api";
import { onFrame, startFrames, wake } from "./frames";
import { whyStopped } from "./downloads";
import { connectLooks } from "./looks";
import type { Looks } from "./looks";
import type { DeviceStatus, EngineEvent, Hud, MeterFrame, ModelStatus, OtherSong, LyricsModelStatus, PlayerStatus, TranslationDownload, Playlist, PrepareStatus, Settings, Track, Update } from "./types";
import { cameBackTo, fromRust, percent, tx, txn } from "../i18n";

interface Toast {
  id: number;
  text: string;
  kind: "info" | "error";
}

export interface AppState {
  ready: boolean;
  /** This macOS can let PalmSong hear other apps. */
  canListen: boolean;
  /** What another app plays, while listening to it. */
  other: OtherSong | null;
  settings: Settings | null;
  library: Track[];
  playlists: Playlist[];
  /** How the controller looks (see looks.ts); null until it's loaded. */
  looks: Looks | null;
  queue: Track[];
  queueIndex: number | null;
  player: PlayerStatus | null;
  device: DeviceStatus | null;
  statusAt: number;
  scan: { done: number; total: number; finished: boolean } | null;
  analysisProgress: Record<string, number>;
  /** Song map builds in progress, by file path. */
  songProgress: Record<string, { stage: string; progress: number }>;
  /** Why a song map couldn't be built, by file path. */
  songError: Record<string, string>;
  /** Songs whose lyrics couldn't be written or timed. */
  lyricsError: Record<string, true>;
  /** Why changes can't be saved. */
  saveTrouble: string | null;
  /** Files that are ready for Song mode. */
  prepared: Record<string, true>;
  /** When PalmSong last wrote lyrics for a file (to fetch them again). */
  lyricsAt: Record<string, number>;
  lyricsModel: LyricsModelStatus | null;
  /** The window that offers the downloads for songs and lyrics is open. */
  downloadsOpen: boolean;
  translationDl: TranslationDownload | null;
  /** The translation window is open. */
  translationOpen: boolean;
  /** A question waiting for yes or no (see askConfirm). */
  confirm: Confirm | null;
  /** The songs whose details are being changed. */
  editing: string[] | null;
  duplicatesOpen: boolean;
  /** Whether there's a newer PalmSong (see updates.ts). */
  update: Update | null;
  /** The window about it is open. */
  updateOpen: boolean;
  /** The song whose lyric is being shared. */
  sharing: Track | null;
  prepare: PrepareStatus | null;
  /** Songs to prepare once the model is there: asking first, then downloading. */
  prepareLater: { ids: string[]; agreed: boolean } | null;
  model: ModelStatus | null;
  /** The song picker sheet is open. */
  picker: boolean;
  toasts: Toast[];
  /** What the controller just changed. */
  hud: Hud | null;
  /** Asking before the lightbar may flash. */
  askFlash: boolean;
  /** The card asking for support: opened with the button, or by itself the first or last time. */
  support: "button" | "first" | "last" | null;
  /** A game has the window to itself. */
  playing: boolean;
  view: ViewId;
  settingsTab: SettingsTab;
  /** Where the Library page is: a tab, or one album or artist. */
  libraryAt: LibraryAt;
  /** The playlist open on the Playlists page (null: all of them). */
  playlistOpen: string | null;
  /** A smart playlist that's being made and isn't saved yet. */
  draft: Playlist | null;
  /** The queue panel is open. */
  queueOpen: boolean;
}

export type LibraryAt =
  | { tab: "songs" | "albums" | "artists" }
  | { tab: "album"; key: string }
  | { tab: "artist"; name: string };

export type ViewId = "feel" | "lyrics" | "library" | "playlists" | "game" | "controller" | "settings";
export type SettingsTab = "general" | "look" | "text" | "controller" | "sync" | "check" | "details" | "data";

let state: AppState = {
  ready: false,
  canListen: false,
  other: null,
  settings: null,
  library: [],
  playlists: [],
  looks: null,
  queue: [],
  queueIndex: null,
  player: null,
  device: null,
  statusAt: 0,
  scan: null,
  analysisProgress: {},
  songProgress: {},
  songError: {},
  lyricsError: {},
  saveTrouble: null,
  prepared: {},
  lyricsAt: {},
  lyricsModel: null,
  downloadsOpen: false,
  translationDl: null,
  translationOpen: false,
  confirm: null,
  editing: null,
  duplicatesOpen: false,
  update: null,
  updateOpen: false,
  sharing: null,
  prepare: null,
  prepareLater: null,
  model: null,
  picker: false,
  toasts: [],
  hud: null,
  askFlash: false,
  support: null,
  playing: false,
  view: "feel",
  settingsTab: "general",
  libraryAt: { tab: "songs" },
  playlistOpen: null,
  draft: null,
  queueOpen: false,
  ...cameBackTo<AppState>(),
};

const listeners = new Set<() => void>();

/** When this window last changed settings itself (to ignore its own echo). */
let localEditAt = 0;

export function getState() {
  return state;
}

export function setState(patch: Partial<AppState> | ((s: AppState) => Partial<AppState>)) {
  const p = typeof patch === "function" ? patch(state) : patch;
  state = { ...state, ...p };
  wake();
  listeners.forEach((l) => l());
}

/** Call `cb` after every state change; returns the unsubscribe. */
export function subscribe(cb: () => void) {
  listeners.add(cb);
  return () => {
    listeners.delete(cb);
  };
}

export function useStore<T>(select: (s: AppState) => T): T {
  return useSyncExternalStore(subscribe, () => select(state));
}

/** Latest meters plus smoothed copies for drawing. */
export const meters: { raw: MeterFrame; smooth: MeterFrame; at: number } = {
  raw: { out_l: 0, out_r: 0, sub: 0, bass: 0, kick: 0, music_l: 0, music_r: 0, limiter_db: 0, auto_gain_db: 0, voice: 0, instrument: 0, drums: 0, orient: [1, 0, 0, 0], position: 0 },
  smooth: { out_l: 0, out_r: 0, sub: 0, bass: 0, kick: 0, music_l: 0, music_r: 0, limiter_db: 0, auto_gain_db: 0, voice: 0, instrument: 0, drums: 0, orient: [1, 0, 0, 0], position: 0 },
  at: 0,
};

/** Smooth the meters towards the latest values, once per frame for everything that draws them. */
function stepMeters(dt: number) {
  const r = meters.raw;
  const s = meters.smooth;
  const att = 1 - Math.exp(-dt / 0.02);
  const rel = 1 - Math.exp(-dt / 0.12);
  for (const k of ["out_l", "out_r", "sub", "bass", "kick", "music_l", "music_r", "voice", "instrument", "drums"] as const) {
    const target = r[k];
    s[k] += (target - s[k]) * (target > s[k] ? att : rel);
  }
  s.orient = r.orient ?? s.orient;
  s.limiter_db = r.limiter_db;
  s.auto_gain_db = r.auto_gain_db;
  s.position = r.position;
}

let toastId = 0;
interface Confirm {
  title: string;
  text: string;
  yes: string;
  /** The yes button deletes or destroys something. */
  danger?: boolean;
  answer: (yes: boolean) => void;
}

/** Ask a yes-or-no question in a box; resolves true on yes. */
export function askConfirm(q: Omit<Confirm, "answer">): Promise<boolean> {
  return new Promise((resolve) =>
    setState({
      confirm: {
        ...q,
        answer: (yes) => {
          setState({ confirm: null });
          resolve(yes);
        },
      },
    }),
  );
}

export function toast(text: string, kind: Toast["kind"] = "info") {
  const id = ++toastId;
  setState((s) => ({ toasts: [...s.toasts, { id, text, kind }] }));
  setTimeout(() => setState((s) => ({ toasts: s.toasts.filter((t) => t.id !== id) })), kind === "error" ? 6000 : 3200);
}

/** Is a song playing (and not another app's sound)? */
export const songPlaying = (p: PlayerStatus | null | undefined) => p?.state === "playing" && !p.listening;

/** Interpolated playback position for smooth seek bars. */
export function livePosition(): number {
  const p = state.player;
  const o = state.other;
  if (o) return Math.min(o.duration, o.position + (o.playing ? ((performance.now() - state.statusAt) / 1000) * o.rate : 0));
  if (!p) return 0;
  if (!songPlaying(p)) return p.position;
  return Math.min(p.duration, p.position + ((performance.now() - state.statusAt) / 1000) * (p.speed ?? 1));
}

/** Say it once when the controller's battery runs low. */
let saidLow = false;
function watchBattery(d: DeviceStatus) {
  const low = d.connected && d.battery != null && d.battery <= LOW_BATTERY && d.charging === "discharging";
  if (low && !saidLow) toast(tx("The controller's battery is at {left}. Plug it in soon; you can keep playing over the cable.", { left: percent(d.battery! / 100) }));
  // Not again when it wobbles around the limit.
  if (low) saidLow = true;
  else if (d.connected && (d.battery ?? 0) > LOW_BATTERY + 10) saidLow = false;
}

export const LOW_BATTERY = 15;

let hudTimer: number | undefined;
function showHud(hud: Hud) {
  clearTimeout(hudTimer);
  setState({ hud });
  hudTimer = window.setTimeout(() => setState({ hud: null }), 1200);
}

export const setStatus = ({ player, other, device }: Status) => setState({ player, other, device, statusAt: performance.now() });

/** New and changed songs take their place in the library and the queue; gone ones leave the library. */
function putSongs(s: AppState, put: Track[], gone: Set<string>): Pick<AppState, "library" | "queue"> {
  const changed = new Map(put.map((t) => [t.id, t]));
  const known = new Set(s.library.map((t) => t.id));
  const now = (t: Track) => changed.get(t.id) ?? t;
  return {
    library: [...s.library.filter((t) => !gone.has(t.id)).map(now), ...put.filter((t) => !known.has(t.id))],
    queue: s.queue.some((t) => changed.has(t.id)) ? s.queue.map(now) : s.queue,
  };
}

export async function connect() {
  startFrames(() => songPlaying(state.player) || !!state.other?.playing);
  onFrame(stepMeters);
  const seen = () => {
    api.pageSeen(!document.hidden);
    if (!document.hidden) api.status().then(setStatus);
  };
  document.addEventListener("visibilitychange", seen);
  const b = await api.bootstrap();
  setState({
    ready: true,
    canListen: b.canListen,
    settings: b.settings,
    library: b.library,
    queue: b.queue,
    queueIndex: b.queueIndex,
    player: b.player,
    other: b.other,
    device: b.device,
    statusAt: performance.now(),
  });
  await on.meters((m) => {
    meters.raw = m;
    meters.at = performance.now();
    wake();
  });
  watchBattery(b.device);
  await on.status((s) => {
    setStatus(s);
    watchBattery(s.device);
  });
  await on.hud(showHud);
  api.playlists().then((playlists) => setState({ playlists }));
  await on.playlists((playlists) => setState({ playlists }));
  await connectLooks();
  api.lyricsModelStatus(b.settings.lyricsModel ?? "turbo").then((lyricsModel) => setState({ lyricsModel }));
  await on.lyricsModel((lyricsModel) => {
    setState({ lyricsModel });
    if (lyricsModel.error) toast(whyStopped(lyricsModel), "error");
    else if (lyricsModel.installed) toast(tx("PalmSong can write lyrics now"));
  });
  await on.translation((translationDl) => setState({ translationDl }));
  await on.library((library) => {
    setState({ library });
    loadPreparedSoon();
  });
  await on.songs(([put, gone]) => {
    setState(putSongs(state, put, new Set(gone)));
    loadPreparedSoon();
  });
  await on.queueAt((queueIndex) => setState({ queueIndex }));
  await on.queue(([queue, queueIndex]) => setState({ queue, queueIndex }));
  await on.settings((settings) => {
    // Our own change echoed back while still dragging would snap sliders back.
    if (performance.now() - localEditAt > 400) setState({ settings });
  });
  await on.scan((scan) => setState({ scan: scan.finished ? null : scan }));
  await on.scanEnd((e) => {
    setState({ scan: null });
    if (e.stopped) toast(tx("Stopped. The songs added so far stay in the library."));
    else if (e.added) toast(txn(e.added, "Added {n} song to the library", "Added {n} songs to the library"));
    else toast(e.found ? tx("Those songs are already in the library.") : tx("No songs found there."));
  });
  await on.saveTrouble((saveTrouble) => {
    if (state.saveTrouble && !saveTrouble) toast(tx("Your changes are saved."));
    setState({ saveTrouble });
  });
  loadPrepared();
  api.modelStatus().then((model) => setState({ model }));
  await on.model((model) => {
    setState({ model });
    if (model.error) toast(whyStopped(model), "error");
    else if (model.installed && !model.downloading) toast(tx("Song mode is ready"));
    const later = state.prepareLater;
    if (later?.agreed && !model.downloading) {
      setState({ prepareLater: null });
      if (model.installed) api.prepareAll(later.ids);
    }
  });
  await on.engine((e: EngineEvent) => {
    switch (e.type) {
      case "analysisProgress":
        setState((s) => ({ analysisProgress: { ...s.analysisProgress, [e.path]: e.progress } }));
        break;
      case "analysisReady":
        setState((s) => {
          const a = { ...s.analysisProgress };
          delete a[e.path];
          return { analysisProgress: a };
        });
        break;
      case "analysisFailed":
        toast(tx("Couldn't read this song: {error}", { error: fromRust(e.message) }), "error");
        break;
      case "playbackError":
        toast(tx("Can't play {title}: {error}", { title: e.title, error: fromRust(e.error) }), "error");
        break;
      case "playbackSkipped":
        toast(e.stopped ? tx("The next songs can't be opened. If they're on a drive, connect it and press play.") : tx("Skipped songs that can't be opened."), "error");
        break;
      case "songProgress":
        setState((s) => {
          const err = { ...s.songError };
          delete err[e.path];
          return { songProgress: { ...s.songProgress, [e.path]: { stage: e.stage, progress: e.progress } }, songError: err, lyricsError: without(s.lyricsError, e.path) };
        });
        break;
      case "songReady":
        setState((s) => {
          const p = { ...s.songProgress };
          delete p[e.path];
          const err = { ...s.songError };
          delete err[e.path];
          // A map that arrives for a song already marked ready still needs
          // its lyrics fetched again: they get lined up with it.
          return { songProgress: p, songError: err, prepared: { ...s.prepared, [e.path]: true }, lyricsAt: { ...s.lyricsAt, [e.path]: Date.now() } };
        });
        api.status().then(setStatus);
        break;
      case "lyricsReady":
        setState((s) => ({ lyricsAt: { ...s.lyricsAt, [e.path]: Date.now() }, lyricsError: without(s.lyricsError, e.path) }));
        break;
      case "lyricsFailed":
        setState((s) => ({ lyricsError: { ...s.lyricsError, [e.path]: true } }));
        break;
      case "songFailed":
        setState((s) => {
          const p = { ...s.songProgress };
          delete p[e.path];
          return { songProgress: p, songError: { ...s.songError, [e.path]: e.message } };
        });
        break;
      case "prepare":
        setPrepare(e.status);
        break;
      case "trackChanged":
        api.status().then(setStatus);
        break;
    }
  });
}

/** The same object when there's nothing to take out. */
function without(of: Record<string, true>, path: string) {
  if (!of[path]) return of;
  const rest = { ...of };
  delete rest[path];
  return rest;
}

let preparedTimer: ReturnType<typeof setTimeout> | null = null;
/** loadPrepared, once things settle (library updates come in bursts). */
function loadPreparedSoon() {
  if (preparedTimer) clearTimeout(preparedTimer);
  preparedTimer = setTimeout(() => {
    preparedTimer = null;
    loadPrepared();
  }, 400);
}

export async function loadPrepared() {
  const { ready, status } = await api.prepared();
  const prepared: Record<string, true> = {};
  for (const path of ready) prepared[path] = true;
  setState({ prepared, prepare: status });
}

function setPrepare(now: PrepareStatus) {
  const was = state.prepare;
  // Progress of a song that was interrupted or stopped is void.
  const at = now.running ? state.songProgress[now.running] : undefined;
  setState({ prepare: now, songProgress: now.running && at ? { [now.running]: at } : {} });
  if (!was?.active || now.active) return;
  if (now.problem) toast(tx("Stopped preparing: {problem}", { problem: fromRust(now.problem) }), "error");
  else if (now.total > 0 && now.done >= now.total)
    toast(now.failed ? txn(now.failed, "Finished preparing. {n} song didn't work.", "Finished preparing. {n} songs didn't work.") : txn(now.done, "{n} song is ready for Song mode", "{n} songs are ready for Song mode"));
}

/** Make songs ready for Song mode in the background; asks about the model
 * download first when that's missing. */
export function prepareSongs(ids: string[]) {
  if (state.model?.installed) return void api.prepareAll(ids);
  const later = state.prepareLater;
  setState({
    prepareLater: { ids: [...new Set([...(later?.ids ?? []), ...ids])], agreed: !!later?.agreed },
    // These two pages ask about the download and show how far it is.
    view: state.view === "playlists" ? "playlists" : "library",
  });
}

/** Play them all, in order or shuffled. */
export function playAll(list: Track[]) {
  const pool = list.filter((t) => !t.error);
  const first = state.settings?.shuffle ? Math.floor(Math.random() * pool.length) : 0;
  if (pool.length) playTrack(pool[first], pool);
}

/** Play them all in a shuffled order: favourites a little sooner, and no
 *  artist or album twice in a row. */
export function playShuffled(list: Track[]) {
  const ids = list.filter((t) => !t.error).map((t) => t.id);
  if (ids.length) api.playShuffled(ids);
}

export function openPicker(open = true) {
  setState({ picker: open });
}

/** Play a track from the library: the visible list becomes the queue. */
export function playTrack(t: Track, list?: Track[]) {
  const pool = (list ?? state.library).filter((x) => !x.error);
  const ids = pool.map((x) => x.id);
  let idx = ids.indexOf(t.id);
  if (idx < 0) {
    ids.unshift(t.id);
    idx = 0;
  }
  api.queueSet(ids, idx);
}

/** Update settings optimistically and persist. */
export function updateSettings(f: (s: Settings) => Settings) {
  const cur = state.settings;
  if (!cur) return;
  const next = f(structuredClone(cur));
  localEditAt = performance.now();
  setState({ settings: next });
  api.setSettings(next);
}

let paramsTimer: number | undefined;
/** Feel params change continuously while dragging; send at most every 16 ms. */
export function updateParams(f: (p: Settings["params"]) => Settings["params"]) {
  const cur = state.settings;
  if (!cur) return;
  const params = f(structuredClone(cur.params));
  localEditAt = performance.now();
  setState({ settings: { ...cur, params } });
  if (paramsTimer === undefined) {
    paramsTimer = window.setTimeout(() => {
      paramsTimer = undefined;
      const s = state.settings;
      if (s) api.setParams(s.params, s.feelOf ?? null);
    }, 16);
  }
}
