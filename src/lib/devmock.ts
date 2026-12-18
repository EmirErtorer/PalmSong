// Development only: fake engine so the UI can be previewed in a plain
// browser (`pnpm dev`, then open http://localhost:1420). Never bundled into
// the app: main.tsx only imports it when Tauri is absent in a dev build.
import { emit } from "@tauri-apps/api/event";
import { mockConvertFileSrc, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { ListenSettings, ListenStatus, DeviceStatus, OtherSong, PlayerStatus, PrepareStatus, Settings, Track, Update } from "./types";
import type { Chart, Difficulty, Note } from "./game";
import { PRESETS } from "./types";

const params = new URLSearchParams(location.search);

const track = (i: number, title: string, artist: string, album: string, dur: number, codec = "flac", bits: number | null = 16): Track => ({
  id: `t${i}`,
  path: `/music/${title}.${codec}`,
  title,
  artist,
  album,
  track_number: i,
  start: 0,
  end: null,
  duration: dur,
  sample_rate: 44100,
  bits,
  channels: 2,
  codec,
  cover: null,
  error: null,
  year: album === "Ashes" ? 2011 : album === "Dirty Wings" ? 2008 : 2014,
  genre: "Indie",
  album_artist: null,
  disc_number: 1,
});

// ?empty shows the app with no songs.
const library: Track[] = params.has("empty") ? [] : [
  track(1, "Bags of Water", "Josh Woodward", "The Beautiful Machine", 235),
  track(2, "Follow the Road", "Josh Woodward", "The Beautiful Machine", 269, "mp3", null),
  track(3, "Evolution", "Josh Woodward", "The Beautiful Machine", 233, "mp3", null),
  track(4, "Tick Tock", "Josh Woodward", "Ashes", 469, "flac", 24),
  track(6, "Swansong", "Josh Woodward", "Ashes", 212),
  track(7, "Lafayette", "Josh Woodward", "Ashes", 248, "mp3", null),
  track(8, "Afterglow", "Josh Woodward", "Dirty Wings", 201),
  track(9, "Insomnia", "Josh Woodward", "Dirty Wings", 266),
  track(10, "Morning Light", "Lena Hart", "Paper Boats", 194),
  track(11, "Harbour Lights", "Lena Hart", "Paper Boats", 227),
  track(12, "Low Tide", "Lena Hart", "Paper Boats", 251, "mp3", null),
  { ...track(5, "broken file", "", "", 0), artist: null, album: null, error: "file is damaged: file ends before the audio starts" },
];

// ?covers=1: album art for each album, as pictures the page can show.
const art = (hue: number) =>
  "data:image/svg+xml," +
  encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="hsl(${hue} 60% 35%)"/><circle cx="5" cy="5" r="3" fill="hsl(${hue + 40} 70% 60%)"/></svg>`);
if (params.has("covers")) {
  const hues: Record<string, number> = { "The Beautiful Machine": 340, Ashes: 20, "Dirty Wings": 200, "Paper Boats": 140 };
  for (const t of library) if (t.album && hues[t.album] != null) t.cover = art(hues[t.album]);
}

// ?copies=1: some songs a second time, one of them on another album.
if (params.has("copies"))
  library.push(
    ...library.slice(0, 4).map((t, i) => ({ ...t, id: `${t.id}-copy`, path: `/music/Liked Songs/${i} - ${t.title}.mp3`, codec: "mp3", bits: null, album: i === 3 ? "Best of 2011" : t.album })),
  );

// What takes space, kept for the page's life.
const space: Record<string, number> = { models: 1.7e9, prepared: 3.1e8, covers: 1.74e8, words: 2.1e6, leftovers: 4.2e7 };

// The queue, kept for the page's life.
const mockQueue: Track[] = library.slice(0, 7).filter((t) => !t.error);
const mockQi = 0;

// Playlists, kept for the page's life: one of yours with a song that's gone.
let playlists: { id: string; name: string; entries: { id: string; path: string; title: string; artist?: string | null }[]; smart?: unknown }[] = params.has("empty")
  ? []
  : [
      {
        id: "pl1",
        name: "Late night",
        entries: [
          { id: library[3].id, path: library[3].path, title: library[3].title, artist: library[3].artist },
          { id: "missing:/Music/old/Gone Song.mp3", path: "/Music/old/Gone Song.mp3", title: "Gone Song", artist: "Somebody" },
          { id: library[0].id, path: library[0].path, title: library[0].title, artist: library[0].artist },
        ],
        smart: null,
      },
      { id: "pl2", name: "Josh", entries: [], smart: { text: "josh", field: "artist", ready: false, recent: null } },
    ];

let settings: Settings = {
  params: { mode: "subwoofer", master: 0.8, sub: { ...PRESETS.punchy }, beat: { kick: 1, snare: 0.7, hat: 0.35, intensity: 0.85 }, hybrid_bed: 0.4 },
  lights: { mode: "energy", flash_on_beats: false, color: [120, 60, 255], brightness: 0.9, led_meter: true },
  triggers: { mode: "off", strength: 0.6 },
  hapticsPath: "audio",
  lowpass: false,
  offsetMs: 0,
  volume: 1,
  hideDock: false,
  folders: ["/Users/you/Music/Albums", "/Users/you/Downloads/New music"],
  trayPulse: true,
  game: { timingMs: 38, scrollSpeed: 1, buttons: ["l2", "right", "square", "r2"], keys: ["KeyD", "KeyF", "KeyJ", "KeyK"] },
  shuffle: false,
  repeat: "off",
  controllerRemote: true,
  // ?welcome shows the first steps.
  welcomed: !params.has("welcome"),
  outputs: {
    speakers: { name: "MacBook Air Speakers", offsetMs: 0, timingMs: 38 },
    airpods: { name: "AirPods Pro", offsetMs: -25, timingMs: 0 },
  },
  output: "speakers",
};

// ?listen=hearing (or another state) shows the app listening to other apps;
// ?listen=hearing:Spotify to one app.
const [listenState, listenApp = null] = params.get("listen")?.split(":") ?? [];
const listenStatus = (state: ListenStatus["state"], app: string | null, hold: boolean): ListenStatus => ({
  state,
  app,
  hold,
  message: state === "failed" ? "this Mac has no sound output" : null,
  late_ms: hold ? 0 : 12,
});
let listening = listenState ? listenStatus(listenState as ListenStatus["state"], listenApp, false) : null;
if (listenApp) settings.listen = { app: `/Applications/${listenApp}.app`, hold: false };
// &song adds what the other app plays; &song=stream one without an end.
const other = (): OtherSong | null =>
  listening && params.has("song")
    ? {
        app: listenApp ?? "Spotify",
        title: "A Song With Quite a Long Title That Doesn't Fit",
        artist: "Somebody",
        album: null,
        cover: null,
        duration: params.get("song") === "stream" ? 0 : 258,
        position,
        rate: 1,
        playing,
        canNext: true,
        canPrev: params.get("song") !== "stream",
        canSeek: params.get("song") !== "stream",
      }
    : null;
let playing = true;
let clicks = false;
let position = 42;
let speed = 1;
let mockUpdate: Update = { version: "0.1.0", newer: null, checkedAt: null, way: "here", step: { at: "none" } };
/** What lyrics_save was last given, shown as the song's lyrics from then on. */
let savedLyrics: { lines: unknown[]; voices: string[]; singersSet: boolean } | null = null;
const start = performance.now();

const player = (): PlayerStatus => ({
  state: playing ? "playing" : "paused",
  position,
  duration: 235,
  index: 0,
  track: clicks ? null : (library[0] ?? null),
  volume: settings.volume,
  offset_ms: settings.offsetMs,
  speed,
  analysis: { tempo: 129.1, beats: 507, kicks: 871, snares: 816, hats: 296, drops: [11.1], bass_loudness: 0.162, cached: true },
  analyzing: false,
  // ?prepared=1: the song is ready for Song mode.
  song: params.has("prepared") ? { voiced: 0.64, notes: 420, low: 54, high: 75, drum_hits: 619, build_secs: 15, cached: false } : null,
  song_building: false,
  waiting_for_song: false,
  listening,
  stats: {
    music_underruns: 0,
    haptic_underruns: 0,
    music_callbacks: 0,
    haptic_callbacks: 0,
    sync_error_ms: 0.21,
    drift_ppm: 22,
    resyncs: 0,
    music_rate: 48000,
    music_device: "MacBook Air Speakers",
    controller_stream: true,
  },
});

const device: DeviceStatus = {
  connected: true,
  link: "Usb",
  product: "DualSense Wireless Controller",
  edge: false,
  battery: 95,
  charging: "charging",
  firmware: "Jul  4 2025 (update 0x0630)",
  rumble_v2: true,
  audio_device: "DualSense Wireless Controller",
  audio_channels: 4,
  path: "audio",
  haptic_stream: true,
  reports_per_sec: 250,
  error: null,
  test_playing: null,
  colour: null,
};

// ?nopad shows it without a controller, ?battery=9 with a low battery.
if (params.has("nopad")) Object.assign(device, { connected: false, link: null, product: null, battery: null, charging: null, haptic_stream: false });
if (params.has("battery")) Object.assign(device, { battery: Number(params.get("battery")), charging: "discharging" });

// ?link=bluetooth or ?link=bluetooth-hd shows the app as over Bluetooth.
const link = params.get("link");
if (link) Object.assign(device, { link: "Bluetooth", audio_device: null, audio_channels: 0, charging: "discharging", haptic_stream: link.endsWith("hd"), reports_per_sec: link.endsWith("hd") ? 129 : 62 });

// ?game=10 ends it after 10 s, ?grade=0.4 plays worse.
const game: { timer?: number; paused: boolean; time: number } = { paused: false, time: 0 };
function simulateGame(difficulty: Difficulty) {
  clearInterval(game.timer);
  const beat = 60 / 129;
  const duration = Number(params.get("game") ?? 200);
  const notes: Note[] = [];
  const add = (b: number, lane: number, part: Note["part"], hold = 0) => notes.push({ time: 0.5 + b * beat, lane, hold: hold * beat, part });
  for (let bar = 0; bar < duration / beat / 4 - 2; bar++) {
    const b = bar * 4;
    if (bar % 12 === 9) continue;
    add(b, 0, "kick");
    add(b + 1, 3, "snare");
    if (difficulty !== "easy") add(b + 2, 0, "kick");
    add(b + 3, 3, "snare");
    if (bar % 2) add(b + 1.5, 1 + (bar % 4 === 1 ? 1 : 0), "voice");
    if (bar % 4 === 2) add(b, 2, "voice", 2.4);
    if (bar % 4 === 3) add(b + 2.5, 1, "voice");
  }
  notes.sort((x, y) => x.time - y.time);
  const beats = Array.from({ length: Math.floor(duration / beat) }, (_, i) => 0.5 + i * beat);
  const windows: Chart["windows"] = [75, 135, 200];
  emit("game", { type: "chart", notes, difficulty, tempo: 129, duration, title: "Bags of Water", start: 0, beats, downbeats: beats.filter((_, i) => i % 4 === 0), windows });
  const score = { score: 0, combo: 0, max_combo: 0, perfect: 0, great: 0, good: 0, miss: 0, multiplier: 1, accuracy: 1 };
  const luck = Number(params.get("grade") ?? 1);
  let next = 0;
  let last = performance.now();
  Object.assign(game, { paused: false, time: -3 });
  game.timer = window.setInterval(() => {
    const t = performance.now();
    if (!game.paused) game.time += (t - last) / 1000;
    last = t;
    while (next < notes.length && notes[next].time < game.time) {
      const { lane, hold } = notes[next];
      const r = Math.random() / luck;
      const judgment = r < 0.6 ? "perfect" : r < 0.85 ? "great" : r < 0.96 ? "good" : "miss";
      const error_ms = judgment === "miss" ? null : (Math.random() < 0.5 ? -1 : 1) * ({ perfect: 0, great: 75, good: 135 }[judgment] + Math.random() * 60);
      score[judgment]++;
      score.combo = judgment === "miss" ? 0 : score.combo + 1;
      score.max_combo = Math.max(score.max_combo, score.combo);
      score.multiplier = 1 + Math.min(3, Math.floor(score.combo / 10));
      score.score += { perfect: 100, great: 80, good: 50, miss: 0 }[judgment] * score.multiplier;
      score.accuracy = (score.perfect + score.great * 0.8 + score.good * 0.5) / (next + 1);
      if (error_ms != null) emit("game", { type: "press", lane, down: true });
      emit("game", { type: "judgment", hit: { index: next, lane, judgment, error_ms }, score: { ...score } });
      setTimeout(() => emit("game", { type: "press", lane, down: false }), Math.max(80, hold * 1000));
      next++;
    }
    emit("game", { type: "state", time: game.time, at_ms: t, playing: !game.paused, score: { ...score } });
    if (game.time < duration) return;
    clearInterval(game.timer);
    const grade = score.accuracy >= 0.95 ? "S" : score.accuracy >= 0.87 ? "A" : score.accuracy >= 0.75 ? "B" : score.accuracy >= 0.6 ? "C" : "D";
    emit("game-over", { results: { score, grade, difficulty, title: "Bags of Water", trackId: "t1", notes: notes.length }, best: null, newBest: luck === 1 });
  }, 33);
}

let prepare: PrepareStatus = { active: false, running: null, waiting: [], total: 0, done: 0, failed: 0, paused: false, problem: null, pace: null };
const ready = library.slice(0, 1).map((t) => t.path);
let prepareTimer: number | undefined;
function simulatePrepare(paths: string[]) {
  const set = (p: Partial<PrepareStatus>) => {
    prepare = { ...prepare, ...p };
    emit("engine-event", { type: "prepare", status: prepare });
  };
  clearInterval(prepareTimer);
  if (!paths.length) return set({ active: false, running: null, waiting: [] });
  set({ active: true, running: paths[0], waiting: paths.slice(1), total: paths.length, done: 0 });
  let progress = 0;
  prepareTimer = window.setInterval(() => {
    progress += 0.02;
    emit("engine-event", { type: "songProgress", path: prepare.running, stage: "separate", progress });
    if (progress < 1) return;
    progress = 0;
    ready.push(prepare.running!);
    emit("engine-event", { type: "songReady", path: prepare.running, summary: null });
    const [running = null, ...waiting] = prepare.waiting;
    set({ active: !!running, running, waiting, done: prepare.done + 1, pace: 0.35 });
    if (!running) clearInterval(prepareTimer);
  }, 120);
}

export function installMock() {
  mockWindows("main");
  mockConvertFileSrc("macos");
  // Mock pictures are data URLs: shown as they are.
  const internals = (window as unknown as { __TAURI_INTERNALS__: { convertFileSrc: (p: string, protocol?: string) => string } }).__TAURI_INTERNALS__;
  const toAsset = internals.convertFileSrc;
  internals.convertFileSrc = (p, protocol) => (p.startsWith("data:") ? p : toAsset(p, protocol));
  mockIPC(
    (cmd, args) => {
      const a = (args ?? {}) as Record<string, unknown>;
      switch (cmd) {
        case "bootstrap":
          return { settings, library, queue: mockQueue, queueIndex: 0, player: player(), other: other(), device, canListen: true };
        case "get_status":
          return { player: player(), other: other(), device };
        case "set_settings":
          settings = a.settings as Settings;
          return null;
        case "feel_for":
          settings = { ...settings, feelOf: a.what === "all" ? null : `${a.what}:x` };
          emit("settings", settings);
          return null;
        case "set_params":
          settings = { ...settings, params: a.params as Settings["params"] };
          return null;
        case "transport":
          if (listening && !other()) listening = null;
          else if (a.action === "toggle") playing = !playing;
          else if (a.action === "play" || a.action === "pause") playing = a.action === "play";
          return null;
        case "sound_apps":
          return ["Spotify", "Google Chrome", "Music"].map((name, i) => ({ name, path: `/Applications/${name}.app`, playing: i === 0 }));
        case "listen_start": {
          const l = a.listen as ListenSettings;
          settings = { ...settings, listen: l };
          listening = listenStatus(listening?.state ?? "hearing", l.app?.match(/([^/]+)\.app$/)?.[1] ?? null, l.hold);
          return null;
        }
        case "listen_stop":
          listening = null;
          return null;
        case "seek":
          position = a.secs as number;
          return null;
        case "model_status":
          return {
            model: settings.separation ?? "spleeter",
            installed: true,
            sizeMb: settings.separation === "htdemucs" ? 166 : 157,
            downloading: false,
            progress: 1,
            error: null,
          };
        case "prepared":
          return { ready, status: prepare };
        case "prepare_all":
          simulatePrepare(library.filter((t) => (a.ids as string[]).includes(t.id)).map((t) => t.path));
          return null;
        case "tour_play": {
          // Roughly what the engine answers: hits, or long notes.
          const hits = ["kick", "snare", "hat"].includes(a.instrument as string);
          const right = Array.from({ length: 260 }, (_, i) => (hits ? Math.exp(-(i % 55) / 8) * 0.6 : i % 70 < 60 ? 0.7 : 0));
          return [hits ? right : right.map((v) => (a.instrument === "bass" ? v : 0)), right.map((v) => (a.instrument === "bass" ? v * 0.3 : v))];
        }
        case "calibration_start":
          clicks = true;
          return null;
        case "calibration_stop":
          clicks = false;
          return null;
        case "prepare_stop":
          simulatePrepare([]);
          return null;
        case "game_scores":
          return { medium: { score: 48250, accuracy: 0.91, grade: "A", maxCombo: 112, date: 0 } };
        case "game_start":
          simulateGame(a.difficulty as Difficulty);
          return null;
        case "game_stop":
          clearInterval(game.timer);
          return null;
        case "game_key":
          emit("game", { type: "press", lane: a.lane, down: a.down });
          return null;
        case "game_pause":
          game.paused = a.paused as boolean;
          if (!game.paused) game.time -= 2;
          emit("game", { type: "paused", paused: game.paused, no_controller: params.has("gone") });
          return null;
        case "diagnostics":
          return {
            hid: [{ product: "DualSense Wireless Controller", productId: "0x0ce6", link: "Usb", interface: 3, path: "DevSrvsID:1" }],
            audio: [
              { name: "DualSense Wireless Controller", maxChannels: 4, rates: ["48000"], isDefault: false, isController: true },
              { name: "MacBook Air Speakers", maxChannels: 2, rates: ["44100", "48000", "88200", "96000"], isDefault: true, isController: false },
            ],
            device,
            player: player(),
            hidError: null,
          };
        case "playback_speed":
          speed = (args as { speed: number }).speed;
          return null;
        case "lyrics_save":
          savedLyrics = a as unknown as typeof savedLyrics;
          return null;
        case "translation_save":
        case "translation_download":
          return null;
        case "lyrics_state":
          return "written";
        case "translation_remove":
        case "lyrics_model_delete":
          return null;
        case "translation_catalog": {
          const l = (kind: string, code: string, name: string, ownName: string, mb: number, installed = false) => ({
            kind,
            code,
            name,
            ownName,
            size: installed ? 0 : mb * 1e6,
            fullSize: mb * 1e6,
            installed,
          });
          return {
            to: [
              l("to", "en", "English", "English", 118),
              l("to", "es", "Spanish", "Español", 236),
              l("to", "fr", "French", "Français", 229),
              l("to", "de", "German", "Deutsch", 228),
              l("to", "it", "Italian", "Italiano", 254),
              l("to", "pt", "Portuguese", "Português", 235),
              l("to", "tr", "Turkish", "Türkçe", 657, true),
              l("to", "nl", "Dutch", "Nederlands", 238),
              l("to", "ru", "Russian", "Русский", 235),
              l("to", "ja", "Japanese", "日本語", 231),
            ],
            from: [
              l("from", "tr", "Turkish", "Türkçe", 538),
              l("from", "es", "Spanish", "Español", 121, true),
              l("from", "fr", "French", "Français", 114),
              l("from", "de", "German", "Deutsch", 113),
              l("from", "it", "Italian", "Italiano", 139),
              l("from", "ko", "Korean", "한국어", 121),
            ],
            onDisk: 778e6,
          };
        }
        case "lyrics_model_status":
        case "lyrics_model_download": {
          const model = (args as { model: "turbo" | "small" }).model;
          return { model, installed: false, sizeMb: model === "turbo" ? 574 : 190, downloading: false, progress: 0, error: null };
        }
        case "playlists_get":
          return playlists;
        case "queue_add":
        case "queue_add_end": {
          const ids = (args as { ids: string[] }).ids;
          const add = library.filter((t) => ids.includes(t.id));
          if (cmd === "queue_add") mockQueue.splice(mockQi + 1, 0, ...add);
          else mockQueue.push(...add);
          emit("queue", [mockQueue, mockQi]);
          return null;
        }
        case "queue_move": {
          const { from, to } = args as { from: number; to: number };
          const [t] = mockQueue.splice(from, 1);
          mockQueue.splice(to > from ? to - 1 : to, 0, t);
          emit("queue", [mockQueue, mockQi]);
          return null;
        }
        case "covers_info":
          return { bytes: 174_000_000, files: 891, busy: false, done: 0, total: 0, keptSmall: 0 };
        case "queue_clear":
          mockQueue.splice(mockQi + 1);
          emit("queue", [mockQueue, mockQi]);
          return null;
        case "queue_remove":
          mockQueue.splice((args as { index: number }).index, 1);
          emit("queue", [mockQueue, mockQi]);
          return null;
        case "playlist_cover_make": {
          // A picked file named .png or .jpg makes a cover; anything else
          // is refused, as the app does after looking inside the file.
          const { file, song } = (args as { from: { file?: string; song?: string } }).from;
          if (song) return library.find((t) => t.id === song)?.cover ?? Promise.reject("That song has no cover art.");
          return /\.(png|jpe?g)$/i.test(file ?? "") ? art(280) : Promise.reject("That file isn't a JPEG or PNG picture.");
        }
        case "library_merge": {
          const gone = new Set((args as { pairs: [string, string][] }).pairs.map((p) => p[0]));
          library.splice(0, library.length, ...library.filter((t) => !gone.has(t.id)));
          emit("library", [...library]);
          return null;
        }
        case "details_edit": {
          const e = args as { ids: string[]; details: object; cover?: { file?: string } };
          for (const t of library) if (e.ids.includes(t.id)) Object.assign(t, e.details, e.cover ? { cover: art(310) } : {}, { edited: true });
          emit("library", [...library]);
          return null;
        }
        case "plugin:dialog|open":
          return params.get("pick") ?? "/Users/me/Pictures/night.png";
        case "playlist_put": {
          const p = (args as { playlist: (typeof playlists)[number] }).playlist;
          playlists = playlists.some((x) => x.id === p.id) ? playlists.map((x) => (x.id === p.id ? p : x)) : [...playlists, p];
          emit("playlists", playlists);
          return null;
        }
        case "playlist_delete":
          playlists = playlists.filter((x) => x.id !== (args as { id: string }).id);
          emit("playlists", playlists);
          return null;
        case "playlist_export":
        case "playlist_import":
          return null;
        case "plugin:dialog|save":
          return params.get("save");
        case "storage_clear":
        case "storage_info":
          if (a.kind) space[a.kind as string] = 0;
          return Object.entries(space).map(([kind, bytes]) => ({ kind, bytes, files: 3 }));
        case "bug_report":
          return { text: `PalmSong 0.1.0\nmacos 26.5, Mac16,1 (aarch64)\n\nLog\n${"[INFO palmsong] something happened in ~/Music/a.flac\n".repeat(40)}`, folder: "/x" };
        case "playlist_share":
          return 3;
        case "backup_look":
        case "backup_make":
          return { songs: 12, here: 10, playlists: 2 };
        case "save_shared":
          console.info("saved", (args as unknown as Uint8Array).length);
          return null;
        case "picture": {
          const spb = 60 / 129;
          const beats = Array.from({ length: Math.floor(235 / spb) }, (_, i) => i * spb);
          const drums: [number, number][] = [];
          beats.forEach((b, i) => {
            drums.push([b, i % 2 ? 2 : 1 | 8]);
            drums.push([b + spb / 2, 4]);
          });
          const tune = [64, 67, 69, 67, 64, 62, 60, 62, 64, 64, 67, 72, 71, 69, 67];
          const voice: [number, number, number, number][] = [];
          const instrument: [number, number, number, number][] = [];
          for (let t = 8; t < 230; t += spb * 16) {
            tune.forEach((m, k) => {
              const s = t + k * spb * 0.75;
              voice.push([s, s + spb * 0.65, m + (k % 3) * 0.1, 0.5 + 0.4 * Math.sin(k)]);
            });
            for (let k = 0; k < 8; k++) instrument.push([t + k * spb * 2, t + k * spb * 2 + spb * 1.8, 72 + ((k * 5) % 7), 0.5]);
          }
          return {
            duration: 235,
            voice,
            instrument,
            voice_range: [60, 72],
            instrument_range: [72, 79],
            drums,
            beats,
            downbeats: beats.filter((_, i) => i % 4 === 0),
            bass: Array.from({ length: 235 * 20 }, (_, i) => Math.round(255 * (0.4 + 0.35 * Math.sin(i / 37) ** 2))),
            sections: [[0, 60, 0.4], [60, 120, 0.9], [120, 235, 0.6]],
            has_notes: true,
            // Every kind of caption once, a few seconds apart (?captions=0 for none).
            captions:
              params.get("captions") === "0"
                ? []
                : (["fadeIn", "drumsIn", "buildUp", "drop", "instrumental", "solo", "silence", "voiceAlone", "drumsOut", "fadeOut"] as const).flatMap((cue, i) => [0, 1, 2].map((r) => ({ start: 2 + i * 7 + r * 75, end: 6 + i * 7 + r * 75, cue })))
                    .sort((x, y) => x.start - y.start),
          };
        }
        case "song_facts": {
          // Made-up words for a few songs, to try lyrics search.
          const words = [
            "I walked the road alone tonight\nWith nothing but the stars in sight\nAnd I'm too far behind to call your name",
            "Paper boats on a silver tide\nCarry the words I never said\nOh, the river knows where we hide",
            "Se fue la luz de la mañana\nY no me queda nada\nCanto para ti, mi corazón",
          ];
          const out: Record<string, unknown> = {};
          library.forEach((t, i) => {
            out[t.path] = {
              tempo: 90 + ((i * 13) % 50),
              drums: i % 3 === 0 ? 0 : 2 + (i % 4),
              loudness: 0.15 + (i % 5) * 0.08,
              singing: i % 4 === 0 ? 0.05 : 0.5,
              ready: i % 2 === 0,
              lang: i < 3 ? ["en", "en", "es"][i] : null,
              words: i < 3 ? words[i] : null,
              translations: i === 0 ? ["tr"] : [],
              // One of each kind of words: an .lrc with a translation file,
              // plain tags, PalmSong's, and none.
              words_from: i < 3 ? (["file", "tags", "written"] as const)[i] : null,
              timed: i !== 1,
              lrc_translations: i === 0 ? ["tr"] : [],
            };
          });
          return out;
        }
        case "lyrics": {
          // Placeholder words, one line every 4 s, timed word by word.
          const lines = Array.from({ length: 58 }, (_, i) => {
            const start = 2 + i * 4;
            const text = `Line ${i + 1} of the words, sung right here`;
            const words = text.split(" ").map((w, k, all) => ({ start: start + (k * 3) / all.length, end: start + ((k + 1) * 3) / all.length, text: w }));
            // ?duet=1: two voices taking verses of four lines; ?duet=names: named.
            const duet = new URLSearchParams(location.search).get("duet");
            return { start, end: start + 3, text, words, ...(duet ? { voice: Math.floor(i / 4) % 2 } : {}) };
          });
          const duet = new URLSearchParams(location.search).get("duet");
          return {
            lines,
            // ?untimed=1: lyrics that found no times.
            timing: params.has("untimed") ? "none" : "words",
            source: "written",
            ...(savedLyrics ? { source: "file", lines: savedLyrics.lines, voices: savedLyrics.voices, singersSet: savedLyrics.singersSet } : {}),
            ...(!savedLyrics && duet === "names" ? { voices: ["Donna", "Sam"] } : {}),
            translation: { lang: "tr", lines: lines.map((_, k) => `Sözlerin ${k + 1}. satırı, tam burada söylendi`), edited: false },
          };
        }
        case "update_look": {
          // ?update=1: there's a newer version (also early, again, move, page, fail);
          // ?update=no: GitHub can't be reached.
          const want = params.get("update");
          if (want === "no" && a.now) throw "GitHub couldn't be reached. Check your internet connection and try again.";
          if (want && want !== "no" && !mockUpdate.newer) {
            mockUpdate = {
              ...mockUpdate,
              way: want === "move" || want === "page" ? want : "here",
              newer: {
                version: want === "early" ? "0.3.0-beta.1" : "0.2.0",
                early: want === "early",
                tell: want !== "early",
                size: 15_200_000,
                songsAgain: want === "again",
                downloads: want === "early" ? "Song mode has a better model. It asks before downloading it (180 MB)." : null,
                notes: "## Lyrics\n- Say who sings each line\n- **Share** a line as a picture or a [short video](https://example.com)\n\n## Fixes\n- The song list keeps its place",
              },
            };
          }
          mockUpdate.checkedAt = want === "no" ? null : Math.floor(Date.now() / 1000);
          return mockUpdate;
        }
        case "update_told":
          mockUpdate = { ...mockUpdate, newer: mockUpdate.newer && { ...mockUpdate.newer, tell: false } };
          return mockUpdate;
        case "update_get": {
          const say = (step: Update["step"]) => emit("update", (mockUpdate = { ...mockUpdate, step }));
          let got = 0;
          const t = setInterval(() => {
            if (got && mockUpdate.step.at !== "getting") return clearInterval(t);
            got += 1_300_000;
            if (got < 15_200_000) return say({ at: "getting", got, total: 15_200_000 });
            clearInterval(t);
            say(params.get("update") === "fail" ? { at: "failed", why: "The download stopped. Check your internet connection and try again." } : { at: "ready" });
          }, 250);
          return null;
        }
        case "update_cancel":
          emit("update", (mockUpdate = { ...mockUpdate, step: { at: "none" } }));
          return null;
        case "update_install":
          throw "PalmSong wasn't allowed to replace itself. Try again, or use the download page.";
        case "open_update":
          console.log("open_update");
          return null;
        case "open_support":
          console.log("open_support");
          return null;
        default:
          return null;
      }
    },
    { shouldMockEvents: true },
  );
  // Fake meters: a 129 BPM kick with a bass line under it.
  setInterval(() => {
    const t = (performance.now() - start) / 1000;
    if (playing) position += speed / 60;
    const beat = (t * 129) / 60;
    const ph = beat - Math.floor(beat);
    const kick = playing ? Math.exp(-ph * 9) : 0;
    const bass = playing ? 0.35 + 0.25 * Math.sin(t * 2.1) ** 2 : 0;
    const sub = playing ? 0.3 + 0.3 * Math.sin(t * 0.7) ** 2 : 0;
    const out = Math.min(1, kick * 0.5 + bass * 0.5);
    emit("meters", {
      out_l: out,
      out_r: out * (0.85 + 0.15 * Math.sin(t)),
      sub,
      bass,
      kick,
      music_l: out,
      music_r: out,
      limiter_db: 0,
      auto_gain_db: 1.8,
      voice: playing ? Math.max(0, Math.sin(t * 0.9)) * (0.25 + 0.1 * Math.sin(t * 7)) : 0,
      instrument: playing ? 0.15 + 0.12 * Math.sin(t * 0.5) ** 2 : 0,
      drums: playing ? Math.exp(-((beat * 2) % 1) * 9) * 0.45 : 0,
      orient: [1, 0, 0, 0],
      position,
      // window.mockButtons holds buttons down (see MeterFrame.buttons).
      buttons: (window as { mockButtons?: number }).mockButtons ?? 8 << 16,
    });
  }, 1000 / 60);
  setInterval(() => emit("status", { player: player(), other: other(), device }), 250);
}
