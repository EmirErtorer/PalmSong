// Development only: a fake engine, to preview the UI in a plain browser (`pnpm dev`, then
// http://localhost:1420). start.tsx imports it only in a dev build without Tauri, so it's never
// bundled.
import { emit } from "@tauri-apps/api/event";
import { mockConvertFileSrc, mockIPC, mockWindows } from "@tauri-apps/api/mocks";
import type { Difficulty, Parts } from "../../lib/game";
import type { Looks } from "../../lib/looks";
import { genresOf } from "../../lib/music";
import { PRESETS, type Details, type DeviceStatus, type ListenSettings, type ListenStatus, type OtherSong, type Playlist, type PlayerStatus, type Settings, type Track, type Update } from "../../lib/types";
import { game, simulateGame } from "./game";
import { art, library } from "./library";
import { params } from "./params";
import { prepare, ready, simulatePrepare } from "./prepare";
import { lyrics, picture, songFacts } from "./song";
import { catalog } from "./translations";

// What takes space, kept for the page's life.
const pathsOf = (ids: unknown) => library.filter((t) => (ids as string[]).includes(t.id)).map((t) => t.path);
const onList = () => [prepare.running, ...prepare.waiting].filter((p) => p != null);
const space: Record<string, number> = { models: 1.7e9, prepared: 3.1e8, covers: 1.74e8, words: 2.1e6, leftovers: 4.2e7 };

// ?dl=running, lost or stopped: how the model downloads are going.
const dl = params.get("dl");
let kept = [
  { model: "spleeter", bytes: 157e6 },
  { model: "turbo", bytes: 574e6 },
  { model: "small", bytes: 190e6 },
  { model: "translation", bytes: 773e6 },
];

// The queue, kept for the page's life.
const mockQueue: Track[] = library.slice(0, 7).filter((t) => !t.error);
let mockQi = 0;

// Playlists, kept for the page's life: one of yours with a song that's gone.
let playlists: Playlist[] = params.has("empty")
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
      { id: "pl2", name: "Josh", entries: [], smart: { rules: [{ on: "artist", text: "josh" }, { on: "tempo", min: 90, max: 130 }] } },
    ];

// How the controller looks, kept for the page's life.
let looks: Looks = { looks: [], current: "", pictures: [], controllers: {} };

let settings: Settings = {
  params: { mode: params.has("welcome") ? "song" : "subwoofer", master: 0.8, sub: { ...PRESETS.punchy }, beat: { kick: 1, snare: 0.7, hat: 0.35, intensity: 0.85 }, hybrid_bed: 0.4 },
  lights: { mode: "energy", flash_on_beats: false, color: [120, 60, 255], brightness: 0.9, led_meter: true },
  triggers: { mode: "off", strength: 0.6 },
  hapticsPath: "audio",
  lowpass: false,
  offsetMs: 0,
  volume: 1,
  hideDock: false,
  folders: ["/Users/you/Music/Albums", "/Users/you/Downloads/New music"],
  trayPulse: true,
  game: { timingMs: 38, scrollSpeed: 1, parts: "drums", buttons: ["l2", "right", "square", "r2"], keys: ["KeyD", "KeyF", "KeyJ", "KeyK"] },
  shuffle: false,
  repeat: "off",
  controllerRemote: true,
  touchpad: true,
  touchpadLikePhone: false,
  // ?welcome shows the first steps.
  welcomed: !params.has("welcome"),
  // ?setup: nothing is downloaded yet, and the first song asks.
  askedDownloads: !params.has("setup"),
  writeLyrics: true,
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
let mockUpdate: Update = { version: "1.0.0", newer: null, checkedAt: null, way: "here", step: { at: "none" } };
/** What lyrics_save was last given, shown as the song's lyrics from then on. */
let savedLyrics: Parameters<typeof lyrics>[0] = null;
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
  blocked: false,
  error: null,
  test_playing: null,
  colour: params.has("body") ? { code: params.get("body")! } : null,
};

// ?nopad shows it without a controller, ?blocked with one Linux keeps to itself, ?battery=9 with
// a low battery, ?body=01 a black one.
if (params.has("nopad")) Object.assign(device, { connected: false, link: null, product: null, battery: null, charging: null, haptic_stream: false });
if (params.has("blocked")) Object.assign(device, { connected: false, blocked: true });
if (params.has("battery")) Object.assign(device, { battery: Number(params.get("battery")), charging: "discharging" });

// ?link=bluetooth or ?link=bluetooth-hd shows the app as over Bluetooth.
const link = params.get("link");
if (link) Object.assign(device, { link: "Bluetooth", audio_device: null, audio_channels: 0, charging: "discharging", haptic_stream: link.endsWith("hd"), reports_per_sec: link.endsWith("hd") ? 129 : 62 });

export function installMock() {
  mockWindows("main");
  mockConvertFileSrc("macos");
  // Mock pictures are data URLs: shown as they are.
  const internals = (window as unknown as { __TAURI_INTERNALS__: { convertFileSrc: (p: string, protocol?: string) => string } }).__TAURI_INTERNALS__;
  const toAsset = internals.convertFileSrc;
  internals.convertFileSrc = (p, protocol) => {
    const path = protocol === "thumb" ? p.replace(/^(\d+|backdrop)\//, "") : p;
    return path.startsWith("data:") ? path : toAsset(path);
  };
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
          settings = { ...settings, feelOf: a.what === "all" ? null : `${a.what}:${String(a.genre ?? "x").toLowerCase()}` };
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
            installed: !params.has("setup") && !dl,
            sizeMb: settings.separation === "htdemucs" ? 166 : 157,
            downloading: dl === "running" || dl === "lost",
            progress: dl ? 0.42 : 1,
            lost: dl === "lost" || dl === "stopped",
            error: dl === "stopped" ? "the connection was lost" : null,
          };
        case "prepared":
          return { ready, status: prepare };
        case "prepare_all":
          simulatePrepare([...new Set([...onList(), ...pathsOf(a.ids)])].filter((p) => !ready.includes(p)));
          return null;
        case "music_kept":
          return null;
        case "backups_kept":
          return params.has("backups")
            ? [
                { path: "/x/1", at: 1798300000, update: true },
                { path: "/x/2", at: 1798200000, update: false },
              ]
            : [];
        case "unprepare": {
          const gone = pathsOf(a.ids);
          const had = ready.filter((p) => gone.includes(p)).length;
          ready.splice(0, ready.length, ...ready.filter((p) => !gone.includes(p)));
          return had * 1.4e6;
        }
        case "prepare_skip": {
          const gone = pathsOf(a.ids);
          simulatePrepare(onList().filter((p) => !gone.includes(p)));
          return null;
        }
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
          return a.parts === "voice" ? {} : { medium: { score: 48250, accuracy: 0.91, grade: "A", maxCombo: 112, date: 0 } };
        case "game_start":
          simulateGame(a.difficulty as Difficulty, a.parts as Parts);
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
          // ?nolyrics: PalmSong listened and heard no words.
          return params.has("nolyrics") ? "noneFound" : "written";
        case "translation_remove":
        case "lyrics_model_delete":
          return null;
        case "translation_catalog":
          return catalog();
        case "lyrics_model_status":
        case "lyrics_model_download": {
          const model = (args as { model: "turbo" | "small" }).model;
          return { model, installed: false, sizeMb: model === "turbo" ? 574 : 190, downloading: dl === "running", progress: dl ? 0.17 : 0, error: null };
        }
        // ?writes=card and the other kinds show each one.
        case "lyrics_written_on":
          return { kind: params.get("writes") ?? "chip", card: "NVIDIA GeForce RTX 3050 Laptop GPU", speed: 6.4 };
        case "playlists_get":
          return playlists;
        case "play_now": {
          const one = library.filter((t) => t.id === (args as { id: string }).id);
          mockQueue.splice(++mockQi, 0, ...one);
          emit("queue", [mockQueue, mockQi]);
          return null;
        }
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
        case "looks_get":
          return { looks, folder: "" };
        case "looks_put":
          looks = a.looks as Looks;
          return null;
        case "picture_read":
          return fetch(params.get("pick") ?? art(280)).then((r) => r.arrayBuffer());
        case "sticker_save": {
          const png = args as unknown as Uint8Array;
          return `data:image/png;base64,${btoa(Array.from(png, (b) => String.fromCharCode(b)).join(""))}`;
        }
        case "library_merge": {
          const gone = new Set((args as { pairs: [string, string][] }).pairs.map((p) => p[0]));
          library.splice(0, library.length, ...library.filter((t) => !gone.has(t.id)));
          emit("library", [...library]);
          return null;
        }
        case "details_edit": {
          const e = args as { ids: string[]; details: Details; cover?: { file?: string } };
          const { genre_add = [], genre_remove = [], ...rest } = e.details;
          const genre = (t: Track) => genresOf({ genre: [...genresOf(t).filter((g) => !genre_remove.includes(g)), ...genre_add].join() }).join(", ");
          for (const t of library) if (e.ids.includes(t.id)) Object.assign(t, rest, { genre: genre(t) }, e.cover ? { cover: art(310) } : {}, { edited: true });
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
        case "models_kept":
          return kept;
        case "model_delete":
          kept = kept.filter((k) => k.model !== a.model);
          return null;
        case "storage_clear":
        case "storage_info":
          if (a.kind) space[a.kind as string] = 0;
          return Object.entries(space).map(([kind, bytes]) => ({ kind, bytes, files: 3 }));
        case "bug_report":
          return { text: `PalmSong 1.0.0\nmacos 26.5, Mac16,1 (aarch64)\n\nLog\n${"[INFO palmsong] something happened in ~/Music/a.flac\n".repeat(40)}`, folder: "/x" };
        case "playlist_share":
          return 3;
        case "backup_look":
        case "backup_make":
          return { songs: 12, here: 10, playlists: 2 };
        case "save_shared":
          console.info("saved", (args as unknown as Uint8Array).length);
          return null;
        case "picture":
          return picture();
        case "song_facts":
          return songFacts();
        case "lyrics":
          return params.has("nolyrics") ? null : lyrics(savedLyrics);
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
            if (got < 15_200_000) return say({ at: "getting", got, total: 15_200_000, lost: false });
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
        case "open_github":
          console.log("open_github");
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
  setInterval(fakeMeters, 1000 / 60);
  // Like the app: only when something changed, or a song plays.
  let told = "";
  setInterval(() => {
    const s = { player: player(), other: other(), device };
    const key = JSON.stringify(s);
    if (key !== told) emit("status", s);
    told = key;
  }, 250);
}

let metered = "";
/** A 129 BPM kick with a bass line under it. */
function fakeMeters() {
  const t = (performance.now() - start) / 1000;
  if (playing) position += speed / 60;
  const beat = (t * 129) / 60;
  const ph = beat - Math.floor(beat);
  const kick = playing ? Math.exp(-ph * 9) : 0;
  const bass = playing ? 0.35 + 0.25 * Math.sin(t * 2.1) ** 2 : 0;
  const sub = playing ? 0.3 + 0.3 * Math.sin(t * 0.7) ** 2 : 0;
  const voice = playing ? Math.max(0, Math.sin(t * 0.9)) * (0.25 + 0.1 * Math.sin(t * 7)) : 0;
  const instrument = playing ? 0.15 + 0.12 * Math.sin(t * 0.5) ** 2 : 0;
  const drums = playing ? Math.exp(-((beat * 2) % 1) * 9) * 0.45 : 0;
  // In Song mode, one part alone is all there is in both hands.
  const focus = (settings.params.mode === "song" && settings.params.song?.focus) || "all";
  const out = Math.min(1, { all: kick * 0.5 + bass * 0.5, voice: voice * 1.6, instrument: instrument * 1.8, bass, drums: drums * 1.4 }[focus]);
  const meters = {
    out_l: out,
    out_r: out * (0.85 + 0.15 * Math.sin(t)),
    sub,
    bass,
    kick,
    music_l: out,
    music_r: out,
    limiter_db: 0,
    auto_gain_db: 1.8,
    voice,
    instrument,
    drums: focus === "all" || focus === "drums" ? drums : 0,
    orient: [1, 0, 0, 0],
    position,
    // window.mockButtons holds buttons down (see MeterFrame.buttons).
    buttons: (window as { mockButtons?: number }).mockButtons ?? 8 << 16,
  };
  const key = JSON.stringify(meters);
  if (key !== metered) emit("meters", meters);
  metered = key;
}
