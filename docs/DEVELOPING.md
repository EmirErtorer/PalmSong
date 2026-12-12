# Developing PalmSong

How to build, test and look inside PalmSong. For using the app, see the [README](../README.md).

## Requirements

- macOS 13.4 or newer on Apple silicon.
- Rust (stable), Node 20+ and pnpm.
- Xcode Command Line Tools, for the Tauri bundler.

## Run

Development, with hot reload:

```bash
pnpm install
```

```bash
pnpm tauri dev
```

Release build. The result is `target/release/bundle/macos/PalmSong.app` (ad-hoc signed):

```bash
pnpm tauri build
```

The first launch may show macOS's "Allow accessory to connect?" prompt for the controller. Click **Allow**. A locally built app opens normally. On another Mac, right-click it and choose **Open**, or use System Settings → Privacy & Security → **Open Anyway**.

Bluetooth needs the built app: Game Mode wasn't tried with `pnpm tauri dev`.

## Hardware checks without the UI

`doctor` is a command-line tool that proves each hardware path:

```bash
cargo run -p doctor --release -- report
```

`report` lists the controller, battery, firmware and Core Audio devices. Other subcommands:

| Command | What it does |
| --- | --- |
| `haptics all` | plays the test signals on the voice coils (`--path rumble` uses the fallback) |
| `bt check`, `bt feel <path>` | tries HD haptics over Bluetooth: measures delay and gaps, then plays a piece of a song. Steps are in [TESTING.md](../TESTING.md#measuring-the-link) |
| `bt limits` | how many Bluetooth messages get through, with and without Game Mode |
| `bt plan <path>` | without a controller: how many Bluetooth messages a song needs |
| `blink` | cycles the lightbar colours |
| `trigger feedback 6` | sets resistance on both triggers |
| `input` | prints button and trigger input |
| `file <path>` | shows how a file decodes |
| `analyze <path>` | prints the tempo, beats and drops the analysis finds |
| `chart <paths>` | what the Play along notes of prepared songs are made of (`--svg notes.svg` draws them over the stems) |
| `play <path>` | plays the song with haptics and prints sync and underrun stats each second |
| `game <path>` | runs a short game session without the UI |
| `listen apps`, `listen levels` | which apps have sound open, and the levels PalmSong gets from them (`--app Spotify` for one) |
| `listen hits <paths>` | how well live hits match the real drums of songs that are ready for Song mode |
| `model fetch` | downloads and checks the stem separation model (Spleeter, 157 MB, needed for Song mode). Add `--model htdemucs` for HT-Demucs (166 MB, for comparisons only); `--model` works the same way for `stems`, `song` and `model status` |
| `stems <path>` | splits a file into drums, bass, other and vocals WAVs (`--start`, `--secs`, `--out`) |
| `song <path>` | builds the song map, prints the melody as text, and with `--export <folder>` writes haptic renders and a chart |
| `melody <path>` | tracks the melody of a file (for example a vocal stem) and writes it as CSV |
| `palette list` | lists the tactile palette; `palette play`, `palette render` and `palette test` are in [PALETTE.md](PALETTE.md) |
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

The model downloads on first use, from a pinned revision, checked against its SHA-256. The same download without the app:

```bash
cargo run -p doctor --release -- model fetch
```

It ends with `model ready:` and the path (`~/Library/Application Support/dev.emir.palmsong/models/`).

**HT-Demucs** (Meta's Demucs v4) is also built in, for comparisons only: its weights may not be shared, so release builds always use Spleeter. In debug builds, **Splitting songs** at the bottom of the Song panel switches between the two, and each keeps its own prepared songs. [SPLEETER-VS-DEMUCS.md](SPLEETER-VS-DEMUCS.md) compares them.

To check a song without a controller:

```bash
cargo run -p doctor --release -- song "path/to/song.flac" --export song-out
```

`song-out/` then holds `haptics-song.wav` (left hand = left channel, right hand = right channel) for 30 seconds from 0:30 (`--plot-from` picks another start), the same stretch in Subwoofer mode for comparison, `notes.csv` for the whole song, and `song-map.svg`, a chart of the melody with the felt frequency, drum hits and stem activity. The haptic signals sit between 40 and 300 Hz, so you can also listen to them on headphones at a low volume.

## Driving the debug app from the shell

Debug builds (`pnpm tauri dev`) include a small test bridge on `127.0.0.1:47811`, reachable only from this Mac and absent from release builds. `tools/dev.sh` runs JavaScript in the app window, takes window-only screenshots, and brings the window forward:

```bash
tools/dev.sh eval 'return document.querySelector("h1").textContent'
```

```bash
tools/dev.sh shot app.png
```

It's how the UI is tested end to end against the real engine without clicking by hand.

## Project layout

| Path | What |
| --- | --- |
| `crates/dualsense` | Controller protocol: report layouts, trigger effects, USB and Bluetooth HID transport |
| `crates/engine` | Decoding, resampling, analysis, haptic DSP, playback, sync, device manager, game logic |
| `crates/doctor` | Hardware check CLI |
| `src-tauri` | The app shell: commands, menu-bar panel, settings, library, scores |
| `src` | The UI (React, Motion) |
| `docs/` | [Deaf-first plan](DEAF-FIRST-PLAN.md), [tactile palette](PALETTE.md), [architecture](ARCHITECTURE.md), [decisions](DECISIONS.md), [hardware notes](NOTES.md), [protocol](PROTOCOL.md) |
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

## README art

The title and divider are drawn by `tools/readme/banners.py` (see the top of that file for the font).
The divider's shape is 8 s of the song map of "Tick Tock" by Josh Woodward (CC BY 4.0) from 1:15, in `tools/readme/divider-data.json`.

The GIFs are window recordings of a debug build, with the songs from *The Beautiful Machine* by Josh Woodward (CC BY 4.0) only. Nothing else may be heard or shown in them.

1. Build the debug app (`cargo build -p palmsong`) and the recorder (`swiftc -O tools/readme/rec.swift -o target/rec`).
2. Start the app in a home folder of its own with `tools/readme/film.sh <home>`. The top of that file says how to add the bot for Play along and a song for "Any sound". The window stays behind your other windows and doesn't take focus.
3. Add the songs and set up each screen with `tools/dev.sh eval`.
4. Record with `target/rec palmsong <seconds> <dir>/raw/<name>.mov`.
5. Cut and convert with `python3 tools/readme/clips.py <dir>`, then copy the GIFs from `<dir>/gif` to `assets/readme`.

These switches only work in debug builds.
