# PalmSong

Feel your music in your hands. This macOS app plays your local music files and turns them into haptics on a controller plugged in over USB: the voice-coil actuators, the adaptive triggers and the lightbar. Works with DualSense controllers.

The goal is a music experience that Deaf and hard-of-hearing people can feel: the melody, the voice and the shape of a song, not only its bass. See the [deaf-first plan](docs/DEAF-FIRST-PLAN.md).

- **Song** (new, in development): the song is split into voice, drums, bass and other with a machine-learning model, and the voice's melody is tracked. You feel the melody in one hand as a tone that rises and falls with the singing, the bass in the other hand, and drum hits as taps in both. See [Song mode](#song-mode) below.
- **Subwoofer** (default): the bass of whatever you play, tuned for the actuators. It uses a steep crossover, moves sub-bass up an octave into the range the coils feel best, keeps kicks punchy, and evens out loudness from song to song. There are six live controls and four presets (Punchy, Deep, Rumble, Clean).
- **Beat**: designed hits for every kick, snare and hi-hat the analysis finds, panned left and right.
- **Hybrid**: a soft bass bed with beat hits on top.
- **Triggers and lightbar**: a resistance pulse on downbeats, tension that builds before drops, and colour that follows the music's energy with flashes on beats.
- **Menu-bar panel**: mode, intensity, preset, triggers, transport and controller status, without opening the window.
- **Play along**: a rhythm game generated from your own songs. Kicks go to L2/R2 and other hits to the face buttons, with four difficulties. Hits are judged against the audio clock, and you feel them as clicks.

It plays MP3 (MPEG-1/2/2.5, CBR/VBR, gapless), FLAC (8–32-bit, any sample rate, multichannel, cue sheets), WAV, AIFF, ALAC, AAC/M4A and Ogg Vorbis.

## Requirements

- macOS 13.4 or newer on Apple silicon. The code also builds for Intel; see the end of this file.
- The controller connected with a **USB-C data cable**. Bluetooth has no audio channel, so it can't carry the HD haptics.
- To build: Rust (stable), Node 20+ and pnpm. Xcode Command Line Tools are needed for the Tauri bundler.

## Run

Development, with hot reload:

```bash
pnpm install
pnpm tauri dev
```

Release build. The result is `target/release/bundle/macos/PalmSong.app` (ad-hoc signed):

```bash
pnpm tauri build
```

The first launch may show macOS's "Allow accessory to connect?" prompt for the controller. Click **Allow**. A locally built app opens normally. If you copy it to another Mac, right-click it and choose **Open**, or use System Settings → Privacy & Security → **Open Anyway**.

## Hardware checks without the UI

`doctor` is a command-line tool that proves each hardware path:

```bash
cargo run -p doctor --release -- report
```

`report` lists the controller, battery, firmware and Core Audio devices. Other subcommands:

| Command | What it does |
| --- | --- |
| `haptics all` | plays the test signals on the voice coils (`--path rumble` uses the fallback) |
| `blink` | cycles the lightbar colours |
| `trigger feedback 6` | sets resistance on both triggers |
| `input` | prints button and trigger input |
| `file <path>` | shows how a file decodes |
| `analyze <path>` | prints the tempo, beats and drops the analysis finds |
| `chart <path>` | prints game chart statistics per difficulty |
| `play <path>` | plays the song with haptics and prints sync and underrun stats each second |
| `game <path>` | runs a short game session without the UI |
| `model fetch` | downloads and checks the stem separation model (166 MB, needed for Song mode) |
| `stems <path>` | splits a file into drums, bass, other and vocals WAVs (`--start`, `--secs`, `--out`) |
| `song <path>` | builds the song map, prints the melody as text, and with `--export <folder>` writes haptic renders and a chart |
| `melody <path>` | tracks the melody of a file (for example a vocal stem) and writes it as CSV |
| `palette list` | lists the tactile palette; `palette play`, `palette render` and `palette test` are in [docs/PALETTE.md](docs/PALETTE.md) |
| `play <path> --mode song` | plays a file in Song mode (`--focus voice`, `--melody-hand left`, `--rich`) |

## Tests

```bash
cargo test
```

This runs the protocol, DSP, analysis, playback-sync, game and decode tests. The decode corpus is generated on first run by `tools/make-corpus.sh`, which needs ffmpeg, lame and flac: `brew install ffmpeg lame flac sox`.

Other checks:

```bash
cargo clippy --workspace --all-targets -- -D warnings
```

```bash
cargo bench -p engine
```

`cargo bench` measures analysis speed.

## Song mode

Song mode needs the stem separation model once. It's HT-Demucs (Meta's Demucs v4) exported to ONNX by StemSplit, 166 MB, downloaded from a pinned revision and checked against its SHA-256. The export is published under MIT; check the licence of the original weights before shipping the app publicly (see [decisions](docs/DECISIONS.md)):

```bash
cargo run -p doctor --release -- model fetch
```

It ends with `model ready:` and the path (`~/Library/Application Support/dev.emir.palmsong/models/`).

The first time a song plays in Song mode, the app builds its **song map** in the background: it separates the stems, tracks the melody on the vocal stem, finds drum hits on the drum stem, and caches the result. That takes about a third of the song's length on an M3 (70 s for a 4-minute song). Until it's ready, Song plays like Hybrid. After that it loads instantly.

To check a song without a controller:

```bash
cargo run -p doctor --release -- song "path/to/song.flac" --export song-out
```

`song-out/` then holds `haptics-song.wav` (left hand = left channel, right hand = right channel) for 30 seconds from 0:30 (`--plot-from` picks another start), the same stretch in Subwoofer mode for comparison, `notes.csv` for the whole song, and `song-map.svg`, a chart of the melody with the felt frequency, drum hits and stem activity. The haptic signals sit between 40 and 300 Hz, so you can also listen to them on headphones at a low volume.

## Project layout

| Path | What |
| --- | --- |
| `crates/dualsense` | Controller protocol: report layouts, trigger effects, USB HID transport |
| `crates/engine` | Decoding, resampling, analysis, haptic DSP, playback, sync, device manager, game logic |
| `crates/doctor` | Hardware check CLI |
| `src-tauri` | The app shell: commands, menu-bar panel, settings, library, scores |
| `src` | The UI (React, Motion, PixiJS) |
| `docs/` | [Deaf-first plan](docs/DEAF-FIRST-PLAN.md), [tactile palette](docs/PALETTE.md), [architecture](docs/ARCHITECTURE.md), [decisions](docs/DECISIONS.md), [hardware notes](docs/NOTES.md), [protocol](docs/PROTOCOL.md) |
| `TESTING.md` | Manual test plan |

## Renaming

`PalmSong` is a placeholder name. To rename everything (product name, window titles, package names, bundle identifier):

```bash
tools/rename.sh "New Name" com.example.newname
```

## Intel Macs

A universal (Intel + Apple silicon) build was tested before Song mode added ONNX Runtime; it hasn't been re-tested since. Its result is `target/universal-apple-darwin/release/bundle/macos/PalmSong.app`:

```bash
pnpm tauri build --target universal-apple-darwin
```

## License

MIT. See [LICENSE](LICENSE). This project isn't affiliated with or endorsed by Sony; "DualSense" is used only to say which controller it works with.
