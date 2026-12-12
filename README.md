# PalmSong

Feel your music in your hands. This macOS app turns your music files, or any sound that plays on the Mac, into haptics on a controller, over a USB cable or Bluetooth: the voice-coil actuators, the adaptive triggers and the lightbar. Works with DualSense controllers.

The goal is a music experience that Deaf and hard-of-hearing people can feel: the melody, the voice and the shape of a song, not only its bass. See the [deaf-first plan](docs/DEAF-FIRST-PLAN.md).

- **Song** (new, in development): the song is split into voice, drums, bass and other with a machine-learning model, and the voice's melody is tracked. You feel the melody in one hand as a tone that rises and falls with the singing, the bass in the other hand, and drum hits as taps in both. See [Song mode](#song-mode) below.
- **Subwoofer** (default): the bass of whatever you play, tuned for the actuators. It uses a steep crossover, moves sub-bass up an octave into the range the coils feel best, keeps kicks punchy, and evens out loudness from song to song. There are six live controls and four presets (Punchy, Deep, Rumble, Clean).
- **Beat**: designed hits for every kick, snare and hi-hat the analysis finds, panned left and right.
- **Hybrid**: a soft bass bed with beat hits on top.
- **Any sound on your Mac**: feel Spotify, Apple Music, YouTube or a film while it plays, in Subwoofer, Beat or Hybrid. The bar shows its title and cover, and the buttons control it. See [below](#any-sound-on-your-mac).
- **Triggers and lightbar**: a resistance pulse on downbeats, tension that builds before drops, and colour that follows the music's energy. Flashing on beats is off until you turn it on.
- **Welcome**: the first start shows how to connect, and lets you feel a kick, a snare, a hi-hat, a bass, a voice and instruments one by one.
- **Remote**: the controller's buttons control the music while PalmSong is in front. See [below](#controls).
- **Menu-bar panel**: mode, intensity, preset, triggers, transport and controller status, without opening the window.
- **Play along**: a rhythm game made from your own songs, with four buttons: **L2** (kick), **D-pad right** (the tune goes down), **□** (the tune goes up) and **R2** (snare). Every note is really in the song. There are four difficulties, and the game learns how early or late you press. See [below](#play-along).

It plays MP3 (MPEG-1/2/2.5, CBR/VBR, gapless), FLAC (8–32-bit, any sample rate, multichannel, cue sheets), WAV, AIFF, ALAC, AAC/M4A and Ogg Vorbis.

## Requirements

- macOS 13.4 or newer on Apple silicon. The code also builds for Intel; see the end of this file.
- For any sound on your Mac: macOS 14.2 or newer. Your own files work without it.
- The controller, connected in one of two ways:
  - **USB-C data cable** (best): full haptics always.
  - **Bluetooth**: full haptics while PalmSong is in full screen, simple rumble while it's in a window. Full haptics also need macOS 14 and Apple silicon. Over Bluetooth, the click of your own hits in Play along comes about 0.1 seconds late. [How to connect](#connecting-over-bluetooth).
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

### Controls

On the controller, while PalmSong is in front and no game is on (you can turn this off in **Settings**):

| Button | What it does |
| --- | --- |
| ✕ | play or pause |
| L1, R1 | previous or next song |
| D-pad up, down | stronger or weaker; hold to go on |
| D-pad left, right | change the mode |

On the keyboard: Space plays or pauses, ⌘K finds a song, ⌘1 to ⌘4 open the pages. The Mac's play keys and Control Center work with your library songs, also while PalmSong is in the background.

Shuffle and repeat are in the bar at the bottom. After a restart your last song is there again, paused where you left it. Starting a library song while PalmSong listens to another app pauses that app.

**Settings** has three tabs:

- **General**: lightbar, triggers, the remote, appearance, and **Show it again** for the welcome.
- **Sync**: for when you feel a hit before or after you hear it. PalmSong remembers the values for each sound output, so headphones and speakers each keep theirs.
- **Controller check**: whether everything works, and a pulse for each hand.

> **Flashing light:** **Flash on beats** makes the lightbar flash with the music, and flashing light can cause seizures in some people. It's off by default, and PalmSong warns you before it turns on. The lightbar's slow colour changes stay.

### Connecting over Bluetooth

1. Unplug the controller and make sure it's off.
2. Hold **Create** (the small button left of the touchpad) and **PS** together until the light blinks fast.
3. On the Mac, open **System Settings → Bluetooth** and click **Connect** next to **DualSense Wireless Controller**. Next time, pressing **PS** is enough.
4. In PalmSong, click **Full screen** above the controller picture. macOS turns on Game Mode, and within a few seconds the stage says **Haptics live**.

In a window it says **Simple rumble** instead. Plugging in the cable switches over by itself. Use the built app for this: Game Mode wasn't tried with `pnpm tauri dev`.

Pairing with the Mac makes the controller forget the PS5. To go back, plug it into the PS5 with the cable and press **PS**.

### Any sound on your Mac

1. In PalmSong, click the round wave button (the last one in the bar at the bottom). The panel on the right now says **Listening to**.
2. The first time, macOS asks whether PalmSong may record the sound of other apps. Click **Allow**. The sound is only turned into haptics; nothing is saved or sent.
3. Play something in any app. The bar at the bottom shows the song, its cover and the app. Play, pause, next, previous and the timeline control that app.
4. To follow one app only, click its name under **Listening to**. An app shows up there once it has opened its sound.
5. Click the wave button again to go back to your songs.

If it says **No sound gets through**, click **Open System Settings**, go to **System Audio Recording** and turn on PalmSong.

- Song mode needs the whole song ahead of time, so it only works with files from your library. Meanwhile you feel Hybrid. The trigger effects also need a file.
- A few apps, like most games, don't tell macOS what they play. Then the bar says **Following along live** and only has a stop button.
- The volume is the one you set in the other app.
- **Over Bluetooth** you feel the sound about a tenth of a second after you hear it. **Hold the sound back** fixes that: PalmSong mutes the other app and plays its sound 0.16 seconds later, together with the haptics. Good for music. In a video the picture then runs ahead of the sound.

### Play along

1. Connect the controller and open **Play**.
2. Pick a song and how hard. Start with **Easy**. On the controller: D-pad up and down for the song, left and right for the difficulty.
3. Click **Start** or press ✕. A song without a ✓ is prepared first, once. That takes about a third of its length, and it needs the same one-time download as Song mode.
4. Press a button when its note reaches the button at the bottom. Keep it down for notes with a long trail.

- You don't have to hit the line exactly, and extra presses cost nothing.
- Everybody presses a little early or late, and wireless headphones add to it. The game learns how much within about ten notes and counts it in. It remembers it for each sound output (**Settings → Sync**, where you can also change the speed of the notes).
- **Options** pauses, then ✕ goes on and ○ quits. On the keyboard: space or Esc.
- Where no drums play, all four buttons follow the tune, from low (L2) to high (R2).

## Hardware checks without the UI

`doctor` is a command-line tool that proves each hardware path:

```bash
cargo run -p doctor --release -- report
```

`report` lists the controller, battery, firmware and Core Audio devices. Other subcommands:

| Command | What it does |
| --- | --- |
| `haptics all` | plays the test signals on the voice coils (`--path rumble` uses the fallback) |
| `bt check`, `bt feel <path>` | tries HD haptics over Bluetooth: measures delay and gaps, then plays a piece of a song. Steps are in [TESTING.md](TESTING.md#measuring-the-link) |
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
| `model fetch` | downloads and checks the stem separation model (Spleeter, 157 MB, needed for Song mode). Add `--model htdemucs` for HT-Demucs (166 MB); `--model` works the same way for `stems`, `song` and `model status` |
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

Song is the first mode on the Feel page, and the default for new installs.

1. **One-time download.** The first time, the Song panel on the right offers **Download (157 MB)**. The model is Deezer's Spleeter (4 stems), exported to ONNX by Best-Practice, downloaded from a pinned revision and checked against its SHA-256. It runs on your Mac; nothing is uploaded. Without the app, the same download is:
   ```bash
   cargo run -p doctor --release -- model fetch
   ```
   It ends with `model ready:` and the path (`~/Library/Application Support/dev.emir.palmsong/models/`).

   **Splitting songs**, at the bottom of the Song panel, can switch to HT-Demucs (Meta's Demucs v4, 166 MB, its own download). It separates more cleanly but is about 6 times slower, and its licence doesn't allow sharing PalmSong with it, so it's for testing on your own Mac. Songs prepared with one model stay prepared when you switch back. [docs/SPLEETER-VS-DEMUCS.md](docs/SPLEETER-VS-DEMUCS.md) compares the two.
2. **Pick a song.** Click the song in the now-playing bar, or press **⌘K** anywhere, to open the song picker. Search, then click a song or press Return. When nothing is playing, the Feel page lists songs to pick too.
3. **The first play of each song prepares it:** the app separates the stems, tracks the voice and the instruments, finds the drum hits, and caches the result (the "song map"). The panel shows the progress. It takes about 11 s for a 4-minute song on an M3 (about 70 s with HT-Demucs). Until it's ready, Song feels like Hybrid. After that it loads instantly, and switching songs cancels the preparation of the one you left.
4. **Controls:** Focus (feel one layer alone, in both hands), Simple or Rich, the melody hand, the level of each layer, and how closely the melody follows the voice. Labels under the controller drawing say what each hand carries.

**To skip the wait, prepare songs ahead of time:** in the Library, press **Prepare all**. It works through the list in the background while you play music or do something else.

- Each song shows a percentage while it's being prepared, and a check mark once it's ready. The strip above the list shows how many are done and roughly how long is left.
- **Stop** ends it at any moment. Songs that are ready stay ready; only the one in progress starts over next time.
- Songs that are ready are skipped, also after a restart. Add a song later and the button says **Prepare 1 more**. With a search typed in, it prepares only the songs you see.
- A song you play that isn't ready jumps the queue, and the list goes on after it.
- On battery below 30% it waits until the Mac is charging. Plugged in, it keeps the Mac from going to sleep on its own while it works.
- It takes about 35 to 40% of the music's length on an M3: around 2 and a half hours for 90 songs. Each prepared song takes 1 to 2 MB.

In the Library, a click on a song plays it, and **+** makes it play next.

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

Song mode splits songs with [Spleeter](https://github.com/deezer/spleeter) by Deezer (code and trained models under MIT), in the ONNX form made by [Best-Practice](https://huggingface.co/Best-Practice/spleeter-4stems-onnx) (Apache-2.0). The model is downloaded on first use, not bundled.

The 3D controller on the Feel page is based on "[Playstation 5 Dualsense](https://sketchfab.com/3d-models/playstation-5-dualsense-878c1f882808477ab81c2fe86d5a3936)" by [AHarmlessPotato](https://sketchfab.com/AHarmlessPotato), licensed under [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/). See [public/models/CREDITS.md](public/models/CREDITS.md) for the changes made.
