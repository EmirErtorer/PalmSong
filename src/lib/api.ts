// Thin typed wrappers over Tauri commands and events.
import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebviewWindow } from "@tauri-apps/api/webviewWindow";
import type { Best, Difficulty, GameEvent, Over, Parts } from "./game";
import type { FactsMap } from "./facts";
import type { Looks } from "./looks";
import { isMac } from "./os";
import type {
  Details, CoverInfo,
  Lyrics,
  LyricsLine,
  KeptModel, LyricsModelName,
  LyricsWrites,
  LyricsModelStatus,
  LyricsState,
  Picture,
  TranslationDownload,
  TranslationCatalog,
  TranslationKind,
  Playlist,
  PlaylistEntry,
  Bootstrap,
  Diagnostics,
  DeviceStatus,
  EngineEvent,
  BackupContents,
  BugReport,
  Update,
  FeelFor,
  Space,
  FeelParams,
  Hud,
  Instrument,
  ListenSettings,
  MeterFrame,
  ModelStatus,
  OtherSong,
  Pad,
  PlayerStatus,
  PrepareStatus,
  Settings,
  SoundApp,
  TestRoute,
  Touch,
  Track,
  Taps,
  KeptBackup,
  MusicKept,
  ScanEnd,
} from "./types";

export type Status = { player: PlayerStatus; other: OtherSong | null; device: DeviceStatus };

export const api = {
  bootstrap: () => invoke<Bootstrap>("bootstrap"),
  songFacts: () => invoke<FactsMap>("song_facts"),
  songFactsRefresh: () => invoke<void>("song_facts_refresh"),
  status: () => invoke<Status>("get_status"),
  libraryAdd: (paths: string[], play = false) => invoke<void>("library_add", { paths, play }),
  /** Each [gone, kept]: the first leaves, the second takes its place in lists. */
  libraryMerge: (pairs: [string, string][]) => invoke<void>("library_merge", { pairs }),
  libraryRemove: (ids: string[]) => invoke<void>("library_remove", { ids }),
  /** Play these songs in a shuffled order. */
  playShuffled: (ids: string[]) => invoke<void>("play_shuffled", { ids }),
  /** The favourites, which shuffle plays a little sooner. */
  setLiked: (ids: string[]) => invoke<void>("set_liked", { ids }),
  queueSet: (ids: string[], start: number | null) => invoke<void>("queue_set", { ids, start }),
  queueAdd: (ids: string[]) => invoke<void>("queue_add", { ids }),
  queueRemove: (index: number) => invoke<void>("queue_remove", { index }),
  queueAddEnd: (ids: string[]) => invoke<void>("queue_add_end", { ids }),
  queueMove: (from: number, to: number) => invoke<void>("queue_move", { from, to }),
  queueClear: () => invoke<void>("queue_clear"),
  revealFile: (path: string) => invoke<void>("reveal_file", { path }),
  /** Stop adding songs; the ones found so far stay. */
  scanStop: () => invoke<void>("scan_stop"),
  musicKept: () => invoke<MusicKept | null>("music_kept"),
  musicKeep: (music: MusicKept) => invoke<void>("music_keep", { music }),
  /** The backups PalmSong made by itself, the latest first. */
  backupsKept: () => invoke<KeptBackup[]>("backups_kept"),
  /** Write a song's lyrics after that failed. */
  lyricsRetry: (path: string) => invoke<void>("lyrics_retry", { path }),
  libraryRescan: () => invoke<void>("library_rescan"),
  coversInfo: () => invoke<CoverInfo>("covers_info"),
  /** Play one song now; the queue carries on after it. */
  playNow: (id: string) => invoke<void>("play_now", { id }),
  playIndex: (index: number) => invoke<void>("play_index", { index }),
  transport: (action: "toggle" | "play" | "pause" | "next" | "prev" | "stop") =>
    invoke<void>("transport", { action }),
  soundApps: () => invoke<SoundApp[]>("sound_apps"),
  listenStart: (listen: ListenSettings) => invoke<void>("listen_start", { listen }),
  /** This window can be seen, or not any more (it then gets no meters). */
  pageSeen: (seen: boolean) => invoke<void>("page_seen", { seen }),
  listenStop: () => invoke<void>("listen_stop"),
  openListenPermission: () => invoke<void>("open_listen_permission"),
  openSupport: () => invoke<void>("open_support"),
  /** The system menus' English texts, each with what it says in the app's language. */
  menuTexts: (texts: Record<string, string>) => invoke<void>("menu_texts", { texts }),
  openTransparency: () => invoke<void>("open_transparency"),
  openGithub: () => invoke<void>("open_github"),
  /** Whether there's a newer version. `now`: ask GitHub whatever the setting. */
  updateLook: (now: boolean) => invoke<Update>("update_look", { now }),
  updateTold: () => invoke<Update>("update_told"),
  updateArrived: () => invoke<{ version: string; ok: boolean } | null>("update_arrived"),
  updateGet: () => invoke<void>("update_get"),
  updateCancel: () => invoke<void>("update_cancel"),
  updateInstall: (page: Record<string, string>) => invoke<void>("update_install", { page }),
  openUpdate: () => invoke<void>("open_update"),
  lyrics: (id: string) => invoke<Lyrics | null>("lyrics", { id }),
  /** `voices`: the singers' names. `singersSet`: who sings what was set by
   *  hand. */
  lyricsSave: (id: string, lines: LyricsLine[], voices: string[], singersSet: boolean, taps?: Taps) =>
    invoke<void>("lyrics_save", { id, lines, voices, singersSet, taps }),
  lyricsModelStatus: (model: LyricsModelName) => invoke<LyricsModelStatus>("lyrics_model_status", { model }),
  lyricsModelDownload: (model: LyricsModelName) => invoke<void>("lyrics_model_download", { model }),
  translationCatalog: () => invoke<TranslationCatalog>("translation_catalog"),
  translationDownload: (kind: TranslationKind, lang: string) => invoke<void>("translation_download", { kind, lang }),
  /** Delete one language's models, or all of them with no arguments. */
  translationRemove: (kind?: TranslationKind, code?: string) => invoke<void>("translation_remove", { kind, code }),
  lyricsState: (id: string) => invoke<LyricsState>("lyrics_state", { id }),
  /** Write a card made here to the file chosen. */
  saveShared: (path: string, bytes: Uint8Array) => invoke<void>("save_shared", bytes, { headers: { path: encodeURIComponent(path) } }),
  copyText: (text: string) => (isMac ? invoke<void>("copy_text", { text }) : navigator.clipboard.writeText(text)),
  copyPicture: (png: Uint8Array) => invoke<void>("copy_picture", png),
  picture: (id: string) => invoke<Picture | null>("picture", { id }),
  lyricsWrittenOn: (model: LyricsModelName) => invoke<LyricsWrites>("lyrics_written_on", { model }),
  lyricsModelDelete: (model: LyricsModelName) => invoke<void>("lyrics_model_delete", { model }),
  translationSave: (id: string, lang: string, lines: string[]) => invoke<void>("translation_save", { id, lang, lines }),
  playlists: () => invoke<Playlist[]>("playlists_get"),
  playlistPut: (playlist: Playlist) => invoke<void>("playlist_put", { playlist }),
  playlistCoverMake: (from: { file?: string; song?: string }) => invoke<string>("playlist_cover_make", { from }),
  /** Change songs' details in the library (never in their files). */
  detailsEdit: (ids: string[], details: Details, cover?: { file?: string; song?: string } | null) => invoke<void>("details_edit", { ids, details, cover }),
  detailsReset: (ids: string[]) => invoke<void>("details_reset", { ids }),
  looks: () => invoke<{ looks: Looks; folder: string }>("looks_get"),
  looksPut: (looks: Looks) => invoke<void>("looks_put", { looks }),
  /** What's in a picture file someone chose. */
  pictureRead: (path: string) => invoke<ArrayBuffer>("picture_read", { path }),
  /** Keeps a sticker's picture (a PNG); returns its name. */
  stickerSave: (png: Uint8Array) => invoke<string>("sticker_save", png),
  playlistDelete: (id: string) => invoke<void>("playlist_delete", { id }),
  playlistImport: (path: string) => invoke<string>("playlist_import", { path }),
  /** A folder with the list and its songs' lyrics; how many have some. */
  playlistShare: (path: string, entries: PlaylistEntry[]) => invoke<number>("playlist_share", { path, entries }),
  modelsKept: () => invoke<KeptModel[]>("models_kept"),
  modelDelete: (model: KeptModel["model"]) => invoke<void>("model_delete", { model }),
  storageInfo: () => invoke<Space[]>("storage_info"),
  storageClear: (kind: Space["kind"]) => invoke<Space[]>("storage_clear", { kind }),
  bugReport: () => invoke<BugReport>("bug_report"),
  windowError: (text: string) => invoke<void>("window_error", { text }),
  backupMake: (path: string, page: Record<string, string>) => invoke<BackupContents>("backup_make", { path, page }),
  backupLook: (path: string) => invoke<BackupContents>("backup_look", { path }),
  backupRestore: (path: string, page: Record<string, string>) => invoke<Record<string, string>>("backup_restore", { path, page }),
  startAgain: () => invoke<void>("start_again"),
  playlistExport: (path: string, entries: PlaylistEntry[]) => invoke<void>("playlist_export", { path, entries }),
  /** Play this song slower, at the same pitch (0.5 to 1). */
  playbackSpeed: (speed: number) => invoke<void>("playback_speed", { speed }),
  seek: (secs: number) => invoke<void>("seek", { secs }),
  setParams: (params: FeelParams, feelOf: string | null) => invoke<void>("set_params", { params, feelOf }),
  /** Keep this song's mode and intensity for itself, its genre or all songs. */
  feelFor: (what: FeelFor, genre?: string) => invoke<void>("feel_for", { what, genre }),
  setSettings: (settings: Settings) => invoke<void>("set_settings", { settings }),
  deviceTest: (signal: string, route: TestRoute) => invoke<void>("device_test", { signal, route }),
  tourPlay: (instrument: Instrument) => invoke<[number[], number[]]>("tour_play", { instrument }),
  pads: (on: boolean) => invoke<void>("pads", { on }),
  /** A light tick in both hands (0..1); 0 only gets the controller ready for one. */
  tick: (strength: number) => invoke<void>("tick", { strength }),
  gameStart: (trackId: string, difficulty: Difficulty, parts: Parts) => invoke<void>("game_start", { trackId, difficulty, parts }),
  gameStop: () => invoke<void>("game_stop"),
  gamePause: (paused: boolean) => invoke<void>("game_pause", { paused }),
  gameKey: (lane: number, down: boolean) => invoke<void>("game_key", { lane, down }),
  gameScores: (trackId: string, parts: Parts) => invoke<Partial<Record<Difficulty, Best>>>("game_scores", { trackId, parts }),
  touring: (on: boolean) => invoke<void>("touring", { on }),
  calibrationStart: (bpm: number) => invoke<void>("calibration_start", { bpm }),
  calibrationStop: () => invoke<void>("calibration_stop"),
  controllerAllow: () => invoke<void>("controller_allow"),
  fullScreen: (on: boolean) => invoke<void>("full_screen", { on }),
  deviceBlink: () => invoke<void>("device_blink"),
  diagnostics: () => invoke<Diagnostics>("diagnostics"),
  modelStatus: () => invoke<ModelStatus>("model_status"),
  modelDownload: () => invoke<void>("model_download"),
  songRetry: () => invoke<void>("song_retry"),
  prepared: () => invoke<{ ready: string[]; status: PrepareStatus }>("prepared"),
  prepareAll: (ids: string[]) => invoke<void>("prepare_all", { ids }),
  prepareStop: () => invoke<void>("prepare_stop"),
  prepareSkip: (ids: string[]) => invoke<void>("prepare_skip", { ids }),
  /** Gives the bytes freed. */
  unprepare: (ids: string[]) => invoke<number>("unprepare", { ids }),
  openMain: () => invoke<void>("open_main"),
};

/** What's sent to this window only, or to all. */
const own: typeof listen = (event, f) => getCurrentWebviewWindow().listen(event, f);

export const on = {
  meters: (f: (m: MeterFrame) => void): Promise<UnlistenFn> => own<MeterFrame>("meters", (e) => f(e.payload)),
  status: (f: (s: Status) => void) =>
    own<Status>("status", (e) => f(e.payload)),
  library: (f: (t: Track[]) => void) => listen<Track[]>("library", (e) => f(e.payload)),
  playlists: (f: (p: Playlist[]) => void) => listen<Playlist[]>("playlists", (e) => f(e.payload)),
  /** Changed in another window. */
  looks: (f: (l: Looks) => void) =>
    listen<{ from: string; looks: Looks }>("looks", (e) => e.payload.from !== getCurrentWebviewWindow().label && f(e.payload.looks)),
  songs: (f: (changed: [put: Track[], gone: string[]]) => void) => listen<[Track[], string[]]>("songs", (e) => f(e.payload)),
  queueAt: (f: (index: number | null) => void) => listen<number | null>("queue-at", (e) => f(e.payload)),
  queue: (f: (q: [Track[], number | null]) => void) => listen<[Track[], number | null]>("queue", (e) => f(e.payload)),
  settings: (f: (s: Settings) => void) => listen<Settings>("settings", (e) => f(e.payload)),
  engine: (f: (e: EngineEvent) => void) => listen<EngineEvent>("engine-event", (e) => f(e.payload)),
  update: (f: (u: Update) => void) => listen<Update>("update", (e) => f(e.payload)),
  hud: (f: (h: Hud) => void) => listen<Hud>("hud", (e) => f(e.payload)),
  pad: (f: (b: Pad) => void) => listen<Pad>("pad", (e) => f(e.payload)),
  touch: (f: (t: Touch) => void) => listen<Touch>("touch", (e) => f(e.payload)),
  game: (f: (e: GameEvent) => void) => listen<GameEvent>("game", (e) => f(e.payload)),
  gameOver: (f: (o: Over) => void) => listen<Over>("game-over", (e) => f(e.payload)),
  model: (f: (m: ModelStatus) => void) => listen<ModelStatus>("model-progress", (e) => f(e.payload)),
  translation: (f: (d: TranslationDownload) => void) =>
    listen<TranslationDownload>("translation-progress", (e) => f(e.payload)),
  lyricsModel: (f: (m: LyricsModelStatus) => void) => listen<LyricsModelStatus>("lyrics-model-progress", (e) => f(e.payload)),
  scan: (f: (p: { done: number; total: number; finished: boolean }) => void) =>
    listen<{ done: number; total: number; finished: boolean }>("scan-progress", (e) => f(e.payload)),
  scanEnd: (f: (e: ScanEnd) => void) => listen<ScanEnd>("scan-end", (e) => f(e.payload)),
  /** Why changes can't be saved, and null once they are. */
  saveTrouble: (f: (why: string | null) => void) => listen<string | null>("save-trouble", (e) => f(e.payload)),
};

export const coverUrl = (path: string | null | undefined) => (path ? convertFileSrc(path) : null);

export const AUDIO_EXTENSIONS = ["mp3", "flac", "wav", "wave", "aif", "aiff", "aifc", "m4a", "mp4", "aac", "alac", "ogg", "oga", "caf"];

export function fmtTime(s: number | null | undefined): string {
  if (s == null || !isFinite(s) || s < 0) return "–:––";
  const m = Math.floor(s / 60);
  const sec = Math.floor(s % 60);
  return `${m}:${sec.toString().padStart(2, "0")}`;
}

export function formatBadge(t: Track): string {
  const codec = (t.codec ?? "").replace(/^pcm_.*/, "PCM").toUpperCase();
  const rate = t.sample_rate ? `${(t.sample_rate / 1000).toFixed(t.sample_rate % 1000 ? 1 : 0)}k` : "";
  const bits = t.bits ? `${t.bits}/` : "";
  return [codec, `${bits}${rate}`].filter(Boolean).join(" ");
}

/** A small copy of a cover, `side` pixels across at most (see thumbs.rs). */
export const smallCoverUrl = (path: string, side: number) => convertFileSrc(`${side}/${path}`, "thumb");

/** A cover blurred and darkened, as it lies behind the lyrics. */
export const backdropUrl = (path: string) => convertFileSrc(`backdrop/${path}`, "thumb");
