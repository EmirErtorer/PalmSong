# Architecture

## Crates

```
crates/dualsense   protocol (report layouts, trigger encoders) + USB and Bluetooth HID transport
crates/engine      everything audio and haptic; no UI
crates/doctor      hardware check CLI on top of dualsense + engine
src-tauri          app shell: commands, menu-bar panel, settings, library, scores
src/               UI (React + Motion); renders and sends commands only
```

### Inside them

```
engine/engine.rs        the one entry point (Engine); engine/ has its songs, lyrics and transport
engine/player.rs        real-time playback; player/ has the feeder thread, the haptic core and the output
engine/song/            the song map: stems, melody, drums (build.rs), and how it's stored (store.rs)
engine/lyrics/          reading and writing .lrc files (files.rs), putting words on the singing (fit.rs)
engine/tap/, clock/     one file per system behind the same functions

src-tauri/commands/     what the UI can ask for, one file per topic
src-tauri/background.rs the threads that run next to the window
src-tauri/feed.rs       meters and status, only to windows that are seen and only when they change
src-tauri/thumbs.rs     small copies of covers, as the `thumb` protocol

src/views/              the pages
src/components/         what they're made of; game/, lyrics/, music/ and controller/ are parts of their own
src/lib/                state, the commands (api.ts) and everything that isn't drawn; frames.ts is the one
                        animation loop, which sleeps when nothing moves
src/styles/             one file per part of the app; tokens.css has the colours and sizes, index.css the order
src/dev/mock/           a fake engine, to run the UI in a plain browser (`pnpm dev`)
```

The Rust side owns audio, haptics, timing and input. The UI never sits in a timing path: it gets meters and status as events, and its commands change engine state.

## Threads

```
                         ┌──────────── feeder thread ────────────┐
 AudioSource ──decode──▶ │ downmix → resample to device rate     │──music ring──▶ music callback ──▶ Mac output
 (LocalFileSource,       │          resample to 48 kHz           │                  │ publishes MusicClock
  ClickSource, held      └───────────────────────────────────────┘                  │ (track time ↔ host time)
  live sound)                            │                                          ▼
                                         └────haptic ring (48 kHz)──▶ HapticCore ◀── reads clock, PI-locks
                                                                       │ FeelEngine (Subwoofer/Beat/Hybrid/Song + game fx)
                                                       controller callback (4 ch, writes ch 3/4)
                                                       or the virtual sink thread when no controller

 controller thread: HID hot-plug, haptics enable every 1 s, rumble fallback, lights/triggers at 60 Hz,
                    input reports timestamped on arrival → game session
 analysis worker:   decode → 48 kHz → features → onsets/beats/sections, cached by file hash
 song-map worker:   (Song mode only) decode → 44.1 kHz → stems (Spleeter or HT-Demucs) → melody, drum
                    hits, low-rate bass stem, stem activity; cached by file hash + model; current and
                    next track only
 listen thread:     (other apps' sound) keeps a Core Audio process tap on what was picked and starts a
                    new one when the output device or the app's processes change
 tap callback:      Core Audio's thread: passes the captured sound on and, in direct mode, publishes MusicClock
 queue watcher:     advances the queue when a track ends
 buttons (app):     the remote and the media keys, one after the other
 caretaker (app):   follows the Mac's sound output (sync values) and saves the queue every 15 s
 ui emitter (app):  meters every 15 ms and status every 240 ms at most (feed.rs), engine/game events
 game session:      judges input on the music timeline, drives haptic fx, triggers, lightbar
```

Real-time rules:
- The callbacks only pop from lock-free SPSC rings (`rtrb`), read parameters through `ArcSwap` and atomics, and `try_lock` the haptic core. They never block or allocate.
- Flushes (seek, load, stop) use a generation counter. The feeder fades out, bumps the generation, and waits until both callbacks have drained their ring and acknowledged before pushing new audio.

## Sync

The music callback is the master clock. Each callback publishes "track time *t* is audible at host time *T*", using cpal's playback timestamp, which includes device latency, through a seqlock.

The haptic core asks for the track time audible at its own buffer's playback time, minus the user offset, and compares that with its read head:
- Errors over 80 ms are snapped.
- Smaller errors go through a PI controller that adjusts the read rate by at most ±0.5%. This absorbs the clock drift between the Mac's output and the controller (about 20–45 ppm measured).
- The read head is fractional, using linear interpolation, which is plenty for <300 Hz haptics.

Measured on the target Mac: under 0.6 ms steady-state error and 0 underruns.

## Haptic signal (FeelEngine)

Per sample at 48 kHz, stereo (left and right voice coils):

```
haptic feed (music, LFE included)
  → 18 Hz HPF → width (M/S) → LR4 crossover (60–150 Hz) ─┬─ LR4 < 55 Hz: sub ──┬─ ×(Depth)
                                                          │                    └─ |x| → band-pass: octave up ×(Depth)
                                                          └─ LR4 > 55 Hz: upper bass
  body = upper + sub + octave
  → transient shaper: (fast env / slow env) + kick boost from the analysis (2 ms early), weighted by Punch over a Smoothness-set sustain
  → tone LPF (Smoothness) → auto-gain (song bass loudness → target) → compressor → Intensity × master
  + Beat voices (kick thump, snare tap, hat tick from analysed onsets)
  + game fx voices (a click for Perfect and Great, a softer tap for Good)
  → lookahead limiter (0.92) → fade (pause/seek) → soft clip
```

## Analysis

Streaming front end with constant memory:
- 48 kHz stereo, hop 256, FFT 1024 (both channels in one complex FFT).
- Time-domain LR4 band energies for the low band; log spectral flux for the mid and high bands; per-band stereo balance.

Back end, working on the per-hop features:
- Adaptive-threshold peak picking.
- Kick/snare/hat classification, then local "demote weak".
- Tempo by autocorrelation with a 120 BPM prior.
- Dynamic-programming beat tracking and downbeat phase.
- Bar-energy sections and drops.
- Loudness percentiles for auto-gain.

The result is about 300 KB per song, cached with postcard under the app cache dir and keyed by BLAKE3 of the file contents.

## Song map and Song mode

`engine::song` builds a song map per file, offline, once:

- `stems::Separator` runs the model chosen in Settings (`models::Model`, saved as `separation`): Spleeter (the default) or HT-Demucs, both through ONNX Runtime (the `ort` crate). On the Mac, Spleeter runs on the graphics chip through Core ML, which needs its input size fixed; everything else is on the processor, also when the chip fails. Both stream finished samples to the same sink, in the order drums, bass, other, vocals.
- Spleeter (`song::spleeter`) is four U-Nets, one per stem, that see magnitude spectrograms. The STFT is in Rust (rustfft): 4096-sample periodic Hann frames, 1024 hop, 3072 samples of padding at the front, splits of 512 frames, the networks seeing the lowest 1536 bins (16 kHz). Each stem's mask is its estimate squared over the sum of all four squared (a Wiener-style ratio, so the stems add up to the song), extended above 16 kHz with its mean, applied to the song's complex spectrum and turned back with a weighted overlap-add. Non-finite network output counts as silence.
- HT-Demucs runs on 7.8 s windows of 44.1 kHz stereo with a quarter overlap and linear cross-fades, after normalising the whole song by its mono mean and deviation as the Demucs command line does. For either model, `separate_streaming` hands finished samples to a sink in order, so memory stays at one window whatever the song's length.
- The sink keeps:
  - the vocal stem (mono, 44.1 kHz) for the melody;
  - the bass stem resampled to 2 kHz mono, stored as i16 (about 1 MB for 4 minutes);
  - the drum stem resampled to 48 kHz and fed to the existing `Analyzer`, whose onsets become the song's drum hits, then gated by the drum stem's activity so bleed doesn't count;
  - per-stem RMS at 100 Hz, stored as 0..255 activity.
- `melody::track` is pYIN: YIN difference function by FFT on 2048-sample frames every 10 ms, Beta(2, 18) threshold prior with Boltzmann trough weights, then Viterbi over 20-cent bins × voiced/unvoiced with triangular pitch transitions and a 1% voicing switch. The vocal stem's level gates voicing. The result is cleaned (runs under 50 ms dropped, 5-frame median), then split into notes at voicing gaps, held pitch changes (> 0.7 semitone for 40 ms) and re-attacks (level dips). Short notes merge into their closest neighbour, and legato neighbours under half a semitone apart join.
- `SongCache` stores the map with postcard next to the analysis cache, keyed by the file hash plus `SONG_VERSION`; Spleeter maps add `-spleeter` to the key, so switching models keeps both sets.

`FeelEngine` in Song mode (when the map is there; otherwise it plays like Hybrid):

```
bass stem @ 2 kHz ─interp─▶ Subwoofer chain ──▶ bass hand ×1, melody hand ×0.2 (Rich 0.35)
melody notes + contour ──▶ MelodyVoice: pitch = note (60%) + contour (40%, within ±2 st of the note)
                           singing range (≥ 8 st) → 70–280 Hz, log glide 12 ms, gate 8/60 ms,
                           level 0.45 + 0.55·√level, 30 ms accent on attacks ──▶ melody hand
drum hits (drum stem) ──▶ Tap (kick) / Click (snare) / Hat (Rich only) voices ──▶ both hands
each hand ──▶ its own lookahead limiter (a loud bass never ducks the melody) ──▶ fade ──▶ soft clip
```

Focus routes one layer to both hands (Voice, Bass or Drums) for learning.

## Cable and Bluetooth

`device.rs` opens whichever controller it finds and prefers a cable. On Bluetooth it looks for a cable every 3 seconds and switches when there is one.

- **Cable:** the controller is a Core Audio device. Its callback renders the haptic core into channels 3/4. States (lights, triggers, rumble) go out as HID reports from the controller thread.
- **Bluetooth:** there's no audio device. `bt_out::BtOutput` is a real-time thread that does all the sending, because a write can take up to 90 ms and must not hold up the buttons. The controller thread hands it states, which are merged until the next one may go.
  - **Fast link (Game Mode):** every 21.3 ms it renders 1024 frames of the haptic core for about 0.1 s later, filters them down to 3 kHz and sends them. States go in between, at most 10 a second. The meters are held back by the same 0.1 s, so the screen and the lights match the hands.
  - **Normal link:** only states, at most 30 a second. They carry rumble levels taken from the same meters.
  - `LinkSpeed` tells the two apart by the number of input reports per second (about 130 against 62), judged every 0.4 s.
- A block that's too late to be played in time is dropped, so a stall never shifts what follows.
- Hits in Play along can't be known ahead, so over Bluetooth their feedback is about 0.1 s late.
- Game Mode needs a games category and `LSSupportsGameMode` (`src-tauri/Info.plist`), and the main window in full screen. The `full_screen` command also shows the app in the Dock meanwhile, since macOS has no full screen for apps hidden from it.

## Other apps' sound

`tap.rs` reads what other apps play: on the Mac through a Core Audio process tap (macOS 14.2) on the current output device. `listen.rs` decides what is tapped and gives the sound to the player in one of two ways:

- **Direct:** the apps stay audible. The tap callback publishes the music clock (when each captured sample is heard), the music callback plays silence, and the feeder resamples the sound and passes it on at once. The haptic core keeps its read head just as far behind as this haptic output turns out to need, 1 to 2 ms with the Mac's speakers and the cable. Core Audio sends nothing while no app plays, so a gap counts as silence.
- **Held** (for Bluetooth): the apps are muted, and `HeldSource` plays their sound 0.16 s later through the same path as a file. Everything after that works as usual.

`live.rs` finds kicks, snares and hats and the loudness from the past only, with the features of the song analysis. A hit is known about 15 ms after it happens. The song that was on is parked in the feeder and comes back paused.

### Which song it is

`src-tauri/src/nowplaying.rs` gets the title, cover and position from macOS, and sends play, pause, next, previous and seek back. macOS tells them only to programs that come with it, so a small library (`src-tauri/native/nowplaying.m`, built by `build.rs`, shipped in the app's Frameworks folder) runs inside `/usr/bin/perl` while PalmSong listens. They talk over its input and output, one line each. The library ends when its input does, so it can't outlive the app. The cover is a file in the app's cache folder that's deleted with the song.

Without the library, or on a macOS where it no longer works, the bar says what it's listening to, and there's only a stop button.

## Player controls

- `queue.rs` is the queue with shuffle, repeat and the place to go on after a restart. Shuffle changes the order of the queue itself, and turning it off brings the old order back.
- `Engine::take_over` puts the queue aside for a game or the click track, and `give_back` returns it, paused. Meanwhile `busy()` is true and player buttons do nothing.
- In the shell, `AppState::act` is the one way to play, pause or skip, from the windows, the tray, the media keys (`media.rs`, `native/mediakeys.m`) and the controller (`remote.rs`, which sends what isn't a remote button to the window, where `lib/pad.ts` moves a highlight with it; `touchpad.rs` finds the gestures on its touchpad, and `lib/touch.ts` scrolls with them). `AppState::change` is the one way to change a setting.
- Our own songs are in Control Center only while one is loaded and PalmSong doesn't listen to another app. `nowplaying.m` leaves PalmSong itself out, so that it never follows itself.
- `tour.rs` renders the six instruments of the welcome with the voices that also play them in Song mode, so they feel the same as in a song. Nothing is audible.
- For a debug build next to a PalmSong that's in use, set `PALMSONG_ALONE=1`: it leaves the controller and the media keys alone. `PALMSONG_ALONE=keys` only leaves the controller.

## The controller's look

- `looks.rs` keeps the looks (colours, stickers, the light used with them, which controller wears which) in `looks.json`, and the stickers' pictures as files named after what's in them. Pictures nothing uses are removed at start, because undo may still bring one back before that.
- `src/lib/looks.ts` has the state and undo, for every window. `views/ControllerView.tsx` is the page, `components/design/` its cards.
- There's one 3D scene per window (`components/controller/scene.ts`), handed from page to page. On the Controller page `turn.ts` moves it instead of the real controller's motion, and `editor.ts` handles the pointer.
- `skin.ts` maps the shell's height in 1 mm cells. Stickers lie on that map and the pointer is looked up in it, so the model's triangles are never searched.
- `stickers.ts` presses the stickers that lie still into one picture per side. The one being moved is drawn by the shell's shader from a few numbers. The look is saved when it's let go.
- The vibration dots are drawn over the stickers, always.
- Sony's colour names are never shown: `bodyColours.ts` has our own.

## Game

- `chart.rs` makes the notes from the song map (the separated stems) and the beats:
  - Every candidate is something that happens in the song. Nothing is moved to the beat grid, and nothing is added to give a button work.
  - `Parts` is what the player picked: Drums (kick, snare, hats), Band (kick, snare, instruments), Instruments or Voice. A song with under 0.3 kicks and snares a second plays its instruments instead of Drums or Band.
  - An instrument note is a sudden rise in the instruments' own stem (6 dB beside drums, 4.5 dB alone) that stays up and is too big to be a leak from the drums or the voice. In Band, a section with few of them leaves the instruments out.
  - Each gets a score: for hits and instruments how steady they are over the four bars before and after and where they are in the bar, for the voice whether it starts a phrase, how long and how loud it is.
  - A difficulty takes the highest scores as long as its gaps, its notes per 2 s and its buttons at once allow. Hats only go where kick and snare leave room.
  - Kick is L2, snare R2. Hats are → on beats 1 and 3 and □ on 2 and 4. In Band the tune goes → when it falls and □ when it rises. Instruments and Voice use all four, low to high.
  - Best scores are kept per song, difficulty, part and `CHART_VERSION`.
- `game::Judge` matches presses to the nearest open note on that button. `game::Timing` learns the player's usual offset: the median of the last 16 presses, moved towards in small steps. It's only used for judging. The notes on the screen always follow the real time, or the two would chase each other.
- `session::start_game` prepares the song if needed, then plays it in Song mode with every layer. Input reports are timestamped in the controller thread when they arrive and mapped to song time through the music clock. The triggers count from a light pull.
- Feedback: a click in the hand that hit, through a lock-free queue into the haptic core; the song gets fuller with the streak (60 to 100%); light trigger effects; the lightbar, if flashes are on.
- The page gets the controller's buttons outside a game (`pads` command, `pad` events). During a game the session reads them itself, also Options, ✕ and ○.
- `src/components/game/highway.ts` draws the notes on a 2D canvas. `State` events carry the song time and the Mac's clock at that moment. The canvas works out how far the two clocks are apart from the quickest event and runs on by itself in between.
- Without a controller: `PALMSONG_BOT=70,40` in a debug build plays by itself, 70 ms late and up to 40 ms off. `doctor chart --svg` draws the notes over the stems, and `doctor clicks` writes the song with a click on each.

## Extension points

- **Other platforms:** cpal, hidapi and symphonia are cross-platform. The macOS-specific parts are `clock/mac.rs` (mach time), `tap/mac.rs` (other apps' sound), the tray/panel code and the bundle config.
