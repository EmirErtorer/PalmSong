# Developing PalmSong

How to build, test and look inside PalmSong. For using the app, see the [README](../README.md).

## Requirements

- macOS 13.4 or newer on Apple silicon. For Windows and Linux, see [Windows and Linux](#windows-and-linux).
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
| `bt check`, `bt feel <path>` | tries HD haptics over Bluetooth: measures delay and gaps, then plays a piece of a song. Steps are in [Measuring the Bluetooth link](#measuring-the-bluetooth-link) |
| `bt limits` | how many Bluetooth messages get through, with and without Game Mode |
| `bt plan <path>` | without a controller: how many Bluetooth messages a song needs |
| `blink` | cycles the lightbar colours |
| `trigger feedback 6` | sets resistance on both triggers |
| `input` | prints button and trigger input |
| `file <path>` | shows how a file decodes |
| `analyze <path>` | prints the tempo, beats and drops the analysis finds |
| `chart <paths>` | what the Play along notes of prepared songs are made of, for each part and difficulty, and how clearly the → and □ notes start (`--svg notes.svg` draws them over the stems) |
| `picture <path>` | what the Score view draws of a prepared song, as JSON (`window.songPicture` puts it into the page without the app) |
| `clicks <path> --out clicks.wav` | writes 40 s of a prepared song with a click on every Play along note, a different one per button (`--part`, `--difficulty`, `--from`, `--secs`) |
| `play <path>` | plays the song with haptics and prints sync and underrun stats each second |
| `game <path>` | runs a short game session without the UI |
| `listen apps`, `listen levels` | which apps have sound open, and the levels PalmSong gets from them (`--app Spotify` for one) |
| `listen hits <paths>` | how well live hits match the real drums of songs that are ready for Song mode |
| `model fetch` | downloads and checks the stem separation model (Spleeter, 157 MB, needed for Song mode). Add `--model htdemucs` for HT-Demucs (166 MB, for comparisons only); `--model` works the same way for `stems`, `song` and `model status` |
| `stems <path>` | splits a file into drums, bass, other and vocals WAVs (`--start`, `--secs`, `--out`) |
| `song <path>` | builds the song map, prints the melody as text, and with `--export <folder>` writes haptic renders and a chart |
| `melody <path>` | tracks the melody of a file (for example a vocal stem) and writes it as CSV |
| `palette list` | lists the tactile palette; `palette play all` plays each sensation with its name, `palette render <folder>` writes them as WAV files, and `palette test name`, `same` or `pitch` runs a short test whose answers are saved in the app's data folder |
| `play <path> --mode song` | plays a file in Song mode (`--focus voice`, `--melody-hand left`, `--rich`) |

## Measuring the Bluetooth link

Only needed if something feels wrong over Bluetooth. This takes about 10 minutes and compares HD haptics over Bluetooth with the cable. The Bluetooth steps open a black full-screen window, which turns on Game Mode. Leave it in front; it closes by itself, and Esc closes it early.

1. Quit PalmSong and unplug the controller.
2. Hold **Create** (the small button left of the touchpad) and **PS** together until the light blinks fast.
3. On the Mac, open **System Settings → Bluetooth** and click **Connect** next to **DualSense Wireless Controller**.
4. Put the controller on a table and don't touch it. Run:

   ```bash
   cargo run --release -p doctor -- bt check
   ```

   The light turns blue. It buzzes on its own for about a minute and a half while its motion sensors measure the delay and any gaps. At the end it prints **Best: …** and saves those settings for the next step.
5. Hold the controller and run this, with the path of any song that's ready for Song mode:

   ```bash
   cargo run --release -p doctor -- bt feel "/path/to/song.flac"
   ```

   You feel three pulses in the left hand, three in the right, and a tone that rises for 4 seconds while the light turns green. Then 25 seconds of the song play with the music.
6. Plug in the cable and run the command that step 5 printed at the end. It's the same 25 seconds over USB, to compare how clear it feels and whether it's on the beat.

If the controller stops reacting, press the button in the tiny hole on its back with a paperclip for 5 seconds, then pair it again.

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

**HT-Demucs** (Meta's Demucs v4) is also built in, for comparisons only: its weights may not be shared, so release builds always use Spleeter. In debug builds, **Splitting songs** at the bottom of the Song panel switches between the two, and each keeps its own prepared songs.

To check a song without a controller:

```bash
cargo run -p doctor --release -- song "path/to/song.flac" --export song-out
```

`song-out/` then holds `haptics-song.wav` (left hand = left channel, right hand = right channel) for 30 seconds from 0:30 (`--plot-from` picks another start), the same stretch in Subwoofer mode for comparison, `notes.csv` for the whole song, and `song-map.svg`, a chart of the melody with the felt frequency, drum hits and stem activity. The haptic signals sit between 40 and 300 Hz, so you can also listen to them on headphones at a low volume.

To try writing lyrics on one song (downloads the Whisper model first if it isn't there: 574 MB, or 190 MB with `--whisper small`) and see how long it takes:

```bash
cargo run -p doctor --release -- write-lyrics "path/to/song.flac"
```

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
| `docs/` | [Architecture](ARCHITECTURE.md) and [protocol notes](PROTOCOL.md) |

## Languages

The app's texts are translated in `src/i18n/po`, one file per language. After adding or changing a text, run `pnpm texts`, translate what it added in every file, and run `pnpm texts:check`. The build and every push stop when a text is missing in a language. How it all works is in [tools/l10n/README.md](../tools/l10n/README.md).

## Licences

PalmSong is under the GPL, version 3 or later, so only add libraries whose licence fits with it (MIT, Apache-2.0, BSD, ISC, Zlib and MPL-2.0 do). `pnpm build` collects the licences of everything inside into `public/licences.txt`, which the app shows under Settings > General. `pnpm licences` does it by itself and lists the packages that come without a licence text.

## Windows and Linux

PalmSong builds for Windows (x64 and Arm, Windows 11 or Windows 10 build 20348) and Linux (x64 and Arm). On Windows 11 for Arm, in a virtual machine with a controller on USB, the tests, installing, updating, playing, Song mode, lyrics and "Any sound" were tried, and the same on Ubuntu 26.04 for Arm. Bluetooth on both, a real Intel or AMD computer and other kinds of Linux haven't been tried yet.

What each system uses:

| Part | Windows | Linux |
| --- | --- | --- |
| Haptics | the controller's 4-channel USB sound device (WASAPI) | the same device through ALSA, borrowed from PipeWire or PulseAudio (`crates/engine/src/borrow.rs`) |
| Controller | HID (`hidapi` native backend) | hidraw; needs the udev rule below |
| Timing | performance counter, high-resolution waitable timers, MMCSS "Pro Audio" | `CLOCK_MONOTONIC`, `clock_nanosleep`, `SCHED_FIFO` when allowed (it isn't on Ubuntu, and isn't needed there) |
| Any sound | process loopback (`crates/engine/src/tap/win.rs`) | `parec` and `pactl` from PipeWire or PulseAudio (`tap/linux.rs`) |
| Other app's song | the system media sessions (`src-tauri/src/nowplaying/win.rs`) | MPRIS over D-Bus (`nowplaying/linux.rs`) |
| Media keys | system media controls (`souvlaki`) | MPRIS (`souvlaki`) |
| Writing lyrics | the graphics card (Vulkan) or the processor, whichever is faster | the same |
| Battery, staying awake | power status and power requests | `/sys/class/power_supply`, `systemd-inhibit` |

Not there yet: "Hold the sound back" (it needs the apps muted), Game Mode for Bluetooth (Windows and Linux have no such limit, but the link still has to be measured), and code signing (Windows shows a SmartScreen warning on first launch).

Windows needs Visual Studio 2022 Build Tools (C++ and a Windows SDK), CMake, Ninja and LLVM: the lyrics writer is built with `clang-cl` (`.cargo/config.toml`).

Linux needs these packages to build (Debian and Ubuntu names):

```bash
sudo apt-get install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf libasound2-dev libudev-dev libxdo-dev libssl-dev libvulkan-dev glslc
```

Both also need Vulkan's build tools, for writing lyrics on the graphics card: on Windows the [Vulkan SDK](https://vulkan.lunarg.com/sdk/home), on Linux the last two packages above (the workflow below uses newer ones; glslang 16.7 refuses some of whisper.cpp's shaders). Without them, set `PALMSONG_NO_VULKAN=1` and lyrics are written on the processor.

The graphics card work is done by `palmsong-gpu` (`crates/gpu`), a program beside the app that `tools/gpu-helper.mjs` builds before the app. It's apart because an app built with Vulkan doesn't start without it, and because a bad driver can crash the program that uses it. The app tries each lyrics model once on the cards and on the processor with a stretch of a song, and keeps the faster one (`crates/engine/src/song/card.rs`; the result is in `graphics-card.json` in the models folder). Any crash or hang, and the processor goes on from the last finished stretch. On a Mac a debug build uses the helper when `PALMSONG_GPU` is its path, for trying this out.

The controller needs a udev rule to be opened without root. The `.deb` installs it. With the AppImage, plug in the controller and click **Allow** in PalmSong: it asks for your password and installs the rule. Where there's no password window (`pkexec`), do it by hand:

```bash
sudo cp src-tauri/linux/70-palmsong-dualsense.rules /etc/udev/rules.d/
```

```bash
sudo udevadm control --reload-rules && sudo udevadm trigger
```

Then unplug the controller and plug it in again.

Sharing a lyric as a video needs `gstreamer1.0-plugins-bad`. The `.deb` brings it along; without it the video button isn't shown.

A Linux build runs on systems as new as the one it's made on, or newer. The workflow below uses Ubuntu 24.04, the oldest one with a C++ library new enough for ONNX Runtime.

To build, on the system itself:

```bash
pnpm tauri build
```

The results are in `target/release/bundle/nsis/` (Windows installer), `target/release/bundle/appimage/` and `target/release/bundle/deb/`. The **Build Windows and Linux** workflow (`.github/workflows/build.yml`) builds all four on GitHub when started by hand from the Actions tab.

## Intel Macs

A universal (Intel + Apple silicon) build was tested before Song mode added ONNX Runtime; it hasn't been re-tested since. Its result is `target/universal-apple-darwin/release/bundle/macos/PalmSong.app`:

```bash
pnpm tauri build --target universal-apple-darwin
```

## Releasing

PalmSong looks at this repository's releases, offers a newer one, and installs it when asked. That works only while the repository is public, and only with files signed with the key whose public half is in `src-tauri/tauri.conf.json`.

The private key is never in the repository. Keep a copy somewhere safe: without it, the PalmSongs people already have can't be updated from inside the app again.

1. Set the version in `Cargo.toml` (under `[workspace.package]`), `src-tauri/tauri.conf.json` and `package.json`. A version with a dash, like `0.2.0-beta.1`, is an early version: only people who switched on **Early versions** in Settings get it.
2. Build the Mac app, signed:

   ```bash
   pnpm tauri build --config src-tauri/tauri.release.conf.json
   ```

   Set `TAURI_SIGNING_PRIVATE_KEY` to the key and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` to its password first.

   It makes `PalmSong.app.tar.gz` and `PalmSong.app.tar.gz.sig` in `target/release/bundle/macos/`.
3. Run the **Build Windows and Linux** workflow and download its results. It signs them when the repository has a secret called `TAURI_SIGNING_PRIVATE_KEY` with the key, and one called `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` if it has a password (GitHub: Settings, Secrets and variables, Actions).
4. Make a folder, here called `out`, with the two Mac files in `out/arm64/` and the unzipped workflow results next to it. Add `PalmSong.zip`, the zipped app that the README points to.
5. Write what's new in `notes.md`, as `## Heading` and `- point` lines, then:

   ```bash
   python3 tools/release.py out --notes notes.md
   ```

   It checks the versions and signatures, writes `out/release`, and prints the command that makes a draft release. Nobody sees the draft until you publish it on GitHub.

Songs people prepared must keep working: see `SONG_VERSION` in `crates/engine/src/song/store.rs`. A test reads a song prepared with 0.1.0, and `tools/release.py` refuses a version that can't.

## README art

The title and divider are drawn by `tools/readme/banners.py` (see the top of that file for the font).
The divider's shape is 8 s of the song map of "Tick Tock" by Josh Woodward (CC BY 4.0) from 1:15, in `tools/readme/divider-data.json`.

The GIFs are window recordings of a debug build, with the songs from *The Beautiful Machine* by Josh Woodward (CC BY 4.0) only. Nothing else may be heard or shown in them.

1. Build the debug app (`cargo build -p palmsong`) and the recorder (`swiftc -O tools/readme/rec.swift -o target/rec`).
2. Start the app in a home folder of its own with `tools/readme/film.sh <home>`. The top of that file says how to add the bot for Play along and a song for "Any sound". The window stays behind your other windows and doesn't take focus.
3. Add the songs and set up each screen with `tools/dev.sh eval`.
4. Record with `target/rec palmsong <seconds> <dir>/raw/<name>.mov`.
   The mode clips each use their own controller colour, set before reloading with `localStorage.setItem("palmsong.bodyColour", code)` (`00` white for Song, `02` red for Subwoofer, `05` light blue for Any sound), and click through Focus, the presets or the modes with `tools/dev.sh eval` while they record (the times are in `clips.py`).
5. Cut and convert with `python3 tools/readme/clips.py <dir>`, then copy the GIFs from `<dir>/gif` to `assets/readme`.

The themes, Focus and visualizer clips are made without a window: start the dev server (`pnpm dev`) and run `node tools/readme/themes.mjs <dir>` and `node tools/readme/feel.mjs <dir>`. Their songs and covers are made up.

These switches only work in debug builds.
