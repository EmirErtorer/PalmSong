# Architecture

## Crates

```
crates/dualsense   protocol (report layouts, trigger encoders) + USB HID transport
crates/engine      everything audio and haptic; no UI
crates/doctor      hardware check CLI on top of dualsense + engine
src-tauri          app shell: commands, menu-bar panel, settings, library, scores
src/               UI (React + Motion + PixiJS); renders and sends commands only
```

The Rust side owns audio, haptics, timing and input. The UI never sits in a timing path: it gets meters and status as events, and its commands change engine state.

## Threads

```
                         ┌──────────── feeder thread ────────────┐
 AudioSource ──decode──▶ │ downmix → resample to device rate     │──music ring──▶ music callback ──▶ Mac output
 (LocalFileSource,       │          resample to 48 kHz           │                  │ publishes MusicClock
  ClickSource, later     └───────────────────────────────────────┘                  │ (track time ↔ host time)
  LiveTapSource)                         │                                          ▼
                                         └────haptic ring (48 kHz)──▶ HapticCore ◀── reads clock, PI-locks
                                                                       │ FeelEngine (Subwoofer/Beat/Hybrid + game fx)
                                                       controller callback (4 ch, writes ch 3/4)
                                                       or the virtual sink thread when no controller

 controller thread: HID hot-plug, haptics enable every 1 s, rumble fallback, lights/triggers at 60 Hz,
                    input reports timestamped on arrival → game session
 analysis worker:   decode → 48 kHz → features → onsets/beats/sections, cached by file hash
 queue watcher:     advances the queue when a track ends
 ui emitter (app):  meters every 8 ms, status every 240 ms, engine/game events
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
  + game fx voices (Perfect click, Good tap)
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

## Game

- `game::generate` turns the analysis into a chart per difficulty:
  - candidates are scored by kind, beat position and energy, snapped to the beat grid, and picked greedily under gap and density rules;
  - lanes are assigned with no big jumps on fast runs, and rests are left in breakdowns;
  - holds come on sustained bass and at drops.
- `game::Judge` matches presses to the nearest pending note on that lane within the Good window. It tracks combo, multiplier, holds and accuracy.
- `session::start_game` subscribes to input reports, which are timestamped in the controller thread when they arrive. It maps each report onto track time through the music clock minus the calibrated offsets, then judges.
- Feedback:
  - haptic fx through a lock-free queue into the haptic core;
  - a combo-driven bed gain, and a duck on a miss;
  - trigger resistance ahead of and during trigger notes;
  - lightbar flashes.
- The UI draws the highway with PixiJS. It follows the engine's song clock with gentle correction and gets judgments as events.

## Extension points

- **Live capture:** implement `source::AudioSource` for a Core Audio process tap (`LiveTapSource`). `known_in_advance = false` means no pre-analysis (Subwoofer only). For game lookahead, delay its music output by N seconds and analyse the undelayed signal. The player needs no changes.
- **Bluetooth:** implement `dualsense::Transport` for report 0x31 with a CRC32. Haptics would then use the rumble path, or the undocumented BT audio report if it's ever specified.
- **Other platforms:** cpal, hidapi and symphonia are cross-platform. The macOS-specific parts are `clock.rs` (mach time), the tray/panel code and the bundle config.
