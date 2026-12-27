// Mirrors of the Rust types sent over Tauri. Field names follow serde:
// engine structs are snake_case, app-level payloads camelCase.
import type { Parts } from "./game";

export type FeelMode = "subwoofer" | "beat" | "hybrid" | "song";
/** The melody hand in Song mode; "both" puts everything in both hands. */
export type Hand = "left" | "right" | "both";
export type SongFocus = "all" | "voice" | "instrument" | "bass" | "drums";
export type Preset = "punchy" | "deep" | "rumble" | "clean";
type PlayState = "playing" | "paused" | "stopped";
type HapticsPath = "audio" | "rumble" | "off";
export type TestRoute = "audio" | "rumble" | "front";
type LightMode = "off" | "energy" | "static";
type TriggerMode = "off" | "downbeats" | "tension" | "both";

interface SubwooferParams {
  intensity: number;
  punch: number;
  depth: number;
  crossover: number;
  smoothness: number;
  width: number;
  mono: boolean;
}

interface BeatParams {
  kick: number;
  snare: number;
  hat: number;
  intensity: number;
}

export interface SongParams {
  voice: number;
  instrument: number;
  instrument_texture: number;
  bass: number;
  drums: number;
  rich: boolean;
  melody_hand: Hand;
  focus: SongFocus;
  drum_room: number;
  drum_sound: number;
  syllables: number;
  dynamics: number;
  steps: number;
  low_hz: number;
  high_hz: number;
  wait_until_ready: boolean;
  wait_for_lyrics: boolean;
}

/** Song mode settings as the engine fills them in when missing. */
export const SONG_DEFAULTS: SongParams = {
  voice: 0.5,
  instrument: 0.4,
  instrument_texture: 0,
  bass: 1,
  drums: 1,
  rich: false,
  melody_hand: "right",
  focus: "all",
  drum_room: 0.7,
  drum_sound: 0.7,
  syllables: 0,
  dynamics: 0.7,
  steps: 0,
  low_hz: 70,
  high_hz: 280,
  wait_until_ready: true,
  wait_for_lyrics: true,
};

/** How the engine's other settings come (`Default` in feel.rs and lights.rs). */
export const BEAT_DEFAULTS: BeatParams = { kick: 1, snare: 0.7, hat: 0.35, intensity: 0.85 };
export const MASTER_DEFAULT = 0.8;
export const BASS_BED_DEFAULT = 0.4;

export interface FeelParams {
  mode: FeelMode;
  master: number;
  sub: SubwooferParams;
  beat: BeatParams;
  hybrid_bed: number;
  /** Song mode settings; the engine fills in defaults when missing. */
  song?: SongParams;
}

interface LightSettings {
  mode: LightMode;
  flash_on_beats: boolean;
  color: [number, number, number];
  brightness: number;
  led_meter: boolean;
}

interface TriggerSettings {
  mode: TriggerMode;
  strength: number;
}

interface GameSettings {
  /** How late presses usually are with this sound output; learned. */
  timingMs: number;
  scrollSpeed: number;
  /** What to play along with. */
  parts: Parts;
  /** The controller button of each lane, left to right. */
  buttons: string[];
  /** The key of each lane (KeyboardEvent.code). */
  keys: string[];
}

/** Appearance: always dark or light, or as the system is. */
export type ThemeChoice = "dark" | "light" | "system";

export interface Settings {
  params: FeelParams;
  lights: LightSettings;
  triggers: TriggerSettings;
  hapticsPath: HapticsPath;
  lowpass: boolean;
  offsetMs: number;
  volume: number;
  hideDock: boolean;
  trayPulse: boolean;
  game: GameSettings;
  theme?: ThemeChoice;
  listen?: ListenSettings;
  shuffle: boolean;
  repeat: Repeat;
  /** The controller's buttons control PalmSong while it's in front. */
  controllerRemote: boolean;
  /** So does its touchpad, if the buttons do. */
  touchpad: boolean;
  /** Scrolling with it moves the page with the finger, as on a phone, and not the highlight. */
  touchpadLikePhone: boolean;
  welcomed: boolean;
  /** Sync per sound output, by its id. Only the app changes these two. */
  outputs: Record<string, OutputSync>;
  output: string;
  /** The model that splits songs for Song mode. */
  separation?: SeparationModel;
  /** Write lyrics for songs without any. */
  writeLyrics?: boolean;
  lyricsModel?: LyricsModelName;
  /** What lyrics are written on. */
  lyricsOn?: LyricsOn;
  /** The window that offers the downloads for songs and lyrics was answered. */
  askedDownloads?: boolean;
  /** Translate lyrics into this language (a code like "es"); null: off. */
  translateTo?: string | null;
  /** Turn loud songs down to match quieter ones. */
  levelVolume?: boolean;
  /** Folders added to the library, watched for new files. */
  folders?: string[];
  /** Keep cover art at 600 px to save space. */
  shrinkCovers?: boolean;
  /** Ask GitHub once a day whether there's a newer PalmSong. */
  lookForUpdates?: boolean;
  earlyVersions?: boolean;
  /** Whose mode and intensity is used now: "song:…", "genre:…", or all songs'. */
  feelOf?: string | null;
}

/** A downloaded model and the space it takes. */
export interface KeptModel {
  model: "spleeter" | "htdemucs" | "turbo" | "small" | "translation";
  bytes: number;
}

export interface Space {
  kind: "models" | "prepared" | "covers" | "words" | "leftovers";
  bytes: number;
  files: number;
}

export interface BackupContents {
  songs: number;
  /** Songs whose file is on this computer. */
  here: number;
  playlists: number;
}

export interface Update {
  /** The version that's running. */
  version: string;
  newer: {
    version: string;
    /** Still being tried out. */
    early: boolean;
    notes: string;
    /** The download (bytes). */
    size: number;
    /** Songs have to be prepared again in it. */
    songsAgain: boolean;
    /** What it downloads besides itself, in words. */
    downloads: string | null;
    /** It hasn't been pointed out yet, and is worth it. */
    tell: boolean;
  } | null;
  /** When GitHub last answered (s since 1970). */
  checkedAt: number | null;
  /** Updating from in here, once the app is in Applications, or by hand. */
  way: "here" | "move" | "page";
  step: { at: "none" | "ready" | "installing" } | { at: "getting"; got: number; total: number; lost: boolean } | { at: "failed"; why: string };
}

/** Favourites and plays, as they're kept in the app's data. */
export interface MusicKept {
  /** When they were changed (ms since 1970). */
  at: number;
  favourites: string[];
  plays: Record<string, { n: number; last: number }>;
}

/** A backup PalmSong made by itself. */
export interface KeptBackup {
  path: string;
  /** When (s since 1970). */
  at: number;
  /** Before an update, or else before a backup was used. */
  update: boolean;
}

/** How adding songs went. */
export interface ScanEnd {
  found: number;
  added: number;
  stopped: boolean;
}

export interface BugReport {
  text: string;
  folder: string | null;
}

export type FeelFor = "all" | "genre" | "song";

/** What a translation model is for: showing lyrics in a language ("to"), or songs sung in one ("from"). */
export type TranslationKind = "to" | "from";

/** One downloadable translation language. */
export interface TranslationLanguage {
  kind: TranslationKind;
  code: string;
  name: string;
  ownName: string;
  /** Left to download, in bytes (0 when it's here). */
  size: number;
  /** The whole download, in bytes. */
  fullSize: number;
  installed: boolean;
}

export interface TranslationCatalog {
  to: TranslationLanguage[];
  from: TranslationLanguage[];
  /** Bytes of translation models on this computer. */
  onDisk: number;
}

export interface TranslationDownload {
  kind: TranslationKind | null;
  lang: string;
  downloading: boolean;
  progress: number;
  /** The connection was lost, and it's about to try again. */
  lost?: boolean;
  error: string | null;
  installed: boolean;
}

/** What lyrics are written on; "auto" is the faster one. */
export type LyricsOn = "auto" | "card" | "processor";
export type LyricsModelName = "turbo" | "small";

/** What writes the lyrics while the graphics card is allowed (engine: song/card.rs). */
export type LyricsWrites =
  | { kind: "chip" | "noCard" }
  | { kind: "untried" | "processor" | "failed"; card: string }
  | { kind: "card"; card: string; speed: number };

/** Where a song's lyrics stand. */
/** What's needed to draw a song, in track seconds (see picture.rs). */
export interface Picture {
  duration: number;
  voice: [number, number, number, number][];
  instrument: [number, number, number, number][];
  voice_range: [number, number];
  instrument_range: [number, number];
  /** Time, kinds and 0..1 strength. */
  drums: [number, number, number][];
  beats: number[];
  downbeats: number[];
  bass: number[];
  sections: [number, number, number][];
  has_notes: boolean;
  /** What happens that the words don't say, by time. */
  captions: Caption[];
}

export type Cue = "fadeIn" | "fadeOut" | "silence" | "buildUp" | "drop" | "drumsIn" | "drumsOut" | "instrumental" | "solo" | "voiceAlone";
export interface Caption {
  start: number;
  end: number;
  cue: Cue;
}

export type LyricsState = "own" | "written" | "noneFound" | "waiting" | "off";

/** The model that writes lyrics: is it there, and is a download running. */
export interface LyricsModelStatus {
  model: LyricsModelName;
  installed: boolean;
  sizeMb: number;
  downloading: boolean;
  progress: number;
  /** The connection was lost, and it's about to try again. */
  lost?: boolean;
  error: string | null;
}

export type SeparationModel = "spleeter" | "htdemucs";

export type Repeat = "off" | "all" | "one";

interface OutputSync {
  name: string;
  offsetMs: number;
  timingMs: number;
}

/** The kinds in the touch tour. */
export type Instrument = "kick" | "snare" | "hat" | "bass" | "voice" | "melody";

/** A button on the controller, as the welcome and the Play page get it. */
export type Pad = "square" | "cross" | "circle" | "triangle" | "l1" | "r1" | "l2" | "r2" | "options" | "up" | "right" | "down" | "left";

/** What one finger did on the controller's touchpad: lengths in mm, down is positive. */
export type Touch = { is: "land" } | { is: "scroll"; by: number } | { is: "flick"; by: number } | { is: "page"; by: number } | { is: "click" };

/** What the controller just changed. */
export interface Hud {
  text: string;
  value: number | null;
}

export interface Track {
  id: string;
  path: string;
  title: string;
  artist: string | null;
  album: string | null;
  track_number: number | null;
  start: number;
  end: number | null;
  duration: number | null;
  sample_rate: number | null;
  bits: number | null;
  channels: number | null;
  codec: string | null;
  cover: string | null;
  error: string | null;
  year?: number | null;
  genre?: string | null;
  album_artist?: string | null;
  disc_number?: number | null;
  /** Its details were changed here; the file says something else. */
  edited?: boolean;
}

/** New details for songs: one left out stays, "" or 0 clears it. */
export interface Details {
  title?: string;
  artist?: string;
  album?: string;
  album_artist?: string;
  /** Genres to add to each song, and to take out. The rest stay. */
  genre_add?: string[];
  genre_remove?: string[];
  year?: number;
  track_number?: number;
  disc_number?: number;
}

/** The stem separation model Song mode needs. */
export interface ModelStatus {
  model: SeparationModel;
  installed: boolean;
  sizeMb: number;
  downloading: boolean;
  progress: number;
  /** The connection was lost, and it's about to try again. */
  lost?: boolean;
  error: string | null;
}

interface SongSummary {
  voiced: number;
  notes: number;
  low: number;
  high: number;
  drum_hits: number;
  build_secs: number;
  cached: boolean;
}

interface AnalysisSummary {
  tempo: number;
  beats: number;
  kicks: number;
  snares: number;
  hats: number;
  drops: number[];
  bass_loudness: number;
  cached: boolean;
}

interface EngineStats {
  music_underruns: number;
  haptic_underruns: number;
  music_callbacks: number;
  haptic_callbacks: number;
  sync_error_ms: number;
  drift_ppm: number;
  resyncs: number;
  music_rate: number;
  music_device: string | null;
  controller_stream: boolean;
}

/** What to listen to when playing along with other apps. */
export interface ListenSettings {
  /** Only this app (its path); null is everything. */
  app: string | null;
  /** Mute the apps and play their sound a moment later. */
  hold: boolean;
}

export interface ListenStatus {
  state: "off" | "starting" | "hearing" | "quiet" | "deaf" | "noApp" | "failed";
  /** The chosen app's name; null is everything. */
  app: string | null;
  hold: boolean;
  message: string | null;
  /** How much later than it's heard the sound is felt. */
  late_ms: number;
}

/** What another app plays, when it says so. */
export interface OtherSong {
  app: string;
  title: string;
  artist: string | null;
  album: string | null;
  /** An image file that's gone when the song is. */
  cover: string | null;
  /** 0 for something without an end. */
  duration: number;
  position: number;
  /** Song seconds per second. */
  rate: number;
  playing: boolean;
  canNext: boolean;
  canPrev: boolean;
  canSeek: boolean;
}

/** An app whose sound can be picked. */
export interface SoundApp {
  name: string;
  path: string;
  playing: boolean;
}

export interface PlayerStatus {
  state: PlayState;
  position: number;
  duration: number;
  index: number | null;
  track: Track | null;
  volume: number;
  /** Gain from loudness levelling for this song (1 = none). */
  level?: number;
  offset_ms: number;
  /** How fast the song plays (1 = as it is). */
  speed?: number;
  analysis: AnalysisSummary | null;
  analyzing: boolean;
  song: SongSummary | null;
  song_building: boolean;
  waiting_for_song: boolean;
  /** Set while playing along with other apps. */
  listening?: ListenStatus | null;
  stats: EngineStats;
}

export interface DeviceStatus {
  connected: boolean;
  link: "Usb" | "Bluetooth" | "Unknown" | null;
  product: string | null;
  edge: boolean;
  battery: number | null;
  charging: string | null;
  firmware: string | null;
  rumble_v2: boolean;
  audio_device: string | null;
  audio_channels: number;
  path: HapticsPath;
  /** The voice coils get the full signal, over the cable or Bluetooth. */
  haptic_stream: boolean;
  reports_per_sec: number;
  /** It's there, but the system doesn't let PalmSong open it (Linux). */
  blocked: boolean;
  error: string | null;
  test_playing: string | null;
  /** Body colour from the factory serial, when the firmware reports it. */
  colour?: { code: string } | null;
  /** Tells this controller from others, over the cable and Bluetooth. */
  id?: string | null;
}

export interface MeterFrame {
  out_l: number;
  out_r: number;
  sub: number;
  bass: number;
  kick: number;
  music_l: number;
  music_r: number;
  limiter_db: number;
  auto_gain_db: number;
  voice: number;
  instrument: number;
  drums: number;
  /** Controller orientation quaternion (w, x, y, z), sensor axes. */
  orient: [number, number, number, number];
  /** Held buttons: bit 0 square, 1 cross, 2 circle, 3 triangle, 4 L1, 5 R1,
   * 6 L2, 7 R2, 8 create, 9 options, 10 L3, 11 R3, 12 PS, 13 touchpad,
   * 14 mute; the D-pad hat (0 up, clockwise to 7, 8 none) in bits 16..20. */
  buttons?: number;
  /** Left x, y, right x, y in -1..1, up and right positive. */
  sticks?: [number, number, number, number];
  /** L2, R2 in 0..1. */
  triggers?: [number, number];
  /** Touchpad fingers: x0, y0, x1, y1 in 0..1 from the far left corner,
   * -1 when that finger isn't down. */
  touch?: [number, number, number, number];
  position: number;
}

export interface Bootstrap {
  settings: Settings;
  library: Track[];
  queue: Track[];
  queueIndex: number | null;
  player: PlayerStatus;
  other: OtherSong | null;
  device: DeviceStatus;
  /** Can this macOS let PalmSong hear other apps? */
  canListen: boolean;
}

export interface Diagnostics {
  hid: { product: string | null; productId: string; link: string; interface: number; path: string }[];
  audio: { name: string; maxChannels: number; rates: string[]; isDefault: boolean; isController: boolean }[];
  device: DeviceStatus;
  player: PlayerStatus;
  hidError: string | null;
}

export type EngineEvent =
  | { type: "trackChanged"; index: number | null }
  | { type: "analysisProgress"; path: string; progress: number }
  | { type: "analysisReady"; path: string; summary: AnalysisSummary }
  | { type: "analysisFailed"; path: string; message: string }
  | { type: "playbackError"; title: string; error: string }
  /** Several songs in a row didn't open; `stopped` when none after them did either. */
  | { type: "playbackSkipped"; stopped: boolean }
  | { type: "songProgress"; path: string; stage: string; progress: number }
  | { type: "songReady"; path: string; summary: SongSummary | null }
  | { type: "lyricsReady"; path: string }
  | { type: "lyricsFailed"; path: string }
  | { type: "songFailed"; path: string; message: string }
  | { type: "prepare"; status: PrepareStatus };

/** "Prepare all": songs being made ready for Song mode in the background. */
export interface PrepareStatus {
  active: boolean;
  /** The song being prepared now (also when it's for the player). */
  running: string | null;
  waiting: string[];
  total: number;
  done: number;
  failed: number;
  /** On hold until the Mac is charging. */
  paused: boolean;
  problem: string | null;
  /** Seconds of work per second of music, once a song is finished. */
  pace: number | null;
}

export const PRESETS: Record<Preset, SubwooferParams> = {
  punchy: { intensity: 0.85, punch: 0.8, depth: 0.55, crossover: 110, smoothness: 0.3, width: 1, mono: false },
  deep: { intensity: 0.85, punch: 0.35, depth: 0.95, crossover: 90, smoothness: 0.6, width: 0.9, mono: false },
  rumble: { intensity: 0.95, punch: 0.2, depth: 0.8, crossover: 140, smoothness: 0.9, width: 1, mono: false },
  clean: { intensity: 0.7, punch: 0.5, depth: 0.3, crossover: 80, smoothness: 0.4, width: 1, mono: false },
};

export function matchPreset(p: SubwooferParams): Preset | null {
  for (const [name, v] of Object.entries(PRESETS) as [Preset, SubwooferParams][]) {
    const close = (a: number, b: number, tol: number) => Math.abs(a - b) <= tol;
    if (
      close(p.intensity, v.intensity, 0.005) &&
      close(p.punch, v.punch, 0.005) &&
      close(p.depth, v.depth, 0.005) &&
      close(p.crossover, v.crossover, 0.5) &&
      close(p.smoothness, v.smoothness, 0.005) &&
      close(p.width, v.width, 0.005) &&
      p.mono === v.mono
    )
      return name;
  }
  return null;
}

/** Lines whose starts were tapped. `timed`: the others have times of their own. `along`: the lines
 *  after `from` and before `to` move as much as `from` did, which started at `was`. */
export interface Taps {
  lines: number[];
  along: { from: number; to: number; was: number }[];
  timed: boolean;
  end: number;
}

/** A song's words with their times (seconds into the track). */
export interface LyricsWord {
  start: number;
  end: number;
  text: string;
}
export interface LyricsLine {
  start: number;
  end: number;
  text: string;
  words: LyricsWord[];
  /** Who sings it, in duets: an index into `Lyrics.voices` when the lyrics
   *  name the singers, else one of two voices told apart by ear. */
  voice?: number;
}
/** `LyricsLine.voice` of a line the singers share. */
export const TOGETHER = 255;
export interface Lyrics {
  lines: LyricsLine[];
  /** words/lines: from the file; aligned: from the words heard; guessed: from the sung notes; none: no times yet. */
  timing: "words" | "lines" | "aligned" | "guessed" | "none";
  source: "file" | "tags" | "written";
  lang?: string;
  /** One line per lyrics line ("" where there's none). */
  translation?: { lang: string; lines: string[]; edited: boolean };
  /** The singers' names, when the lyrics give them. */
  voices?: string[];
  /** Who sings what was set by hand. */
  singersSet?: boolean;
}

/** A song in a playlist, kept by id and file so a missing one still shows. */
export interface PlaylistEntry {
  id: string;
  path: string;
  title: string;
  artist?: string | null;
}
/** One rule of a smart playlist. Which of its values count depends on what it's about (smart.ts). */
export interface SmartRule {
  on: string;
  /** The songs it's not true for. */
  not?: boolean;
  /** Any of these. */
  any?: string[];
  text?: string;
  min?: number | null;
  max?: number | null;
}
/** Which songs a smart playlist holds, in what order, and how many. */
export interface Smart {
  /** One rule is enough, rather than all of them. */
  either?: boolean;
  rules: SmartRule[];
  /** Empty: as in the library. */
  order?: string;
  /** This many songs, or minutes of music. */
  limit?: { n: number; minutes?: boolean } | null;
}
export interface Playlist {
  id: string;
  name: string;
  entries: PlaylistEntry[];
  smart?: Smart | null;
  /** A cover chosen for it (a copy in the app's cache); none: the mosaic. */
  cover?: string | null;
}

/** Space the cover art uses, and how a shrink or restore is going. */
export interface CoverInfo {
  bytes: number;
  files: number;
  busy: boolean;
  done: number;
  total: number;
  /** Shrunk covers whose songs couldn't be read again; they stay small. */
  keptSmall: number;
}
