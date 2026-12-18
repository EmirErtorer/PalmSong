<p><img src="assets/readme/palmsong-title.svg" width="45%" alt="PalmSong"><br>
<img src="assets/readme/readme-divider.svg" width="100%" alt=""></p>

**Feel music in your hands.**

![macOS 13.4+](https://img.shields.io/badge/macOS-13.4%2B-ff3d7f?style=for-the-badge&logo=apple&logoColor=white)
![Apple silicon](https://img.shields.io/badge/Apple%20silicon-ff3d7f?style=for-the-badge)
![DualSense](https://img.shields.io/badge/DualSense-USB%20%26%20Bluetooth-ff3d7f?style=for-the-badge)

<img src="assets/readme/hero.gif" width="100%" alt="A 3D controller feeling a song: the left grip lights up with the bass, the right grip with the melody, and both pulse with the drums.">

PalmSong turns music into vibration on a DualSense controller, on your Mac. It's made first for Deaf and hard-of-hearing people: you feel the singer's melody in one hand, the bass in the other, and the drums in both. Everything runs on your Mac, and nothing is uploaded.

https://github.com/user-attachments/assets/eadd19ff-2769-4caf-9cca-ec4698d6fd3c

The 79-second teaser, with sound and captions.

## What you feel

<table>
<tr>
<td width="50%"><img src="assets/readme/song.gif" width="100%" alt="Song mode on a white controller: Focus switches between all parts, the voice, the bass and the drums, and the lanes and the controller follow"><br><b>Song</b><br>The song is split into voice, bass, drums and the rest. The voice's melody rises and falls in one hand, and <b>Focus</b> lets you feel one part alone.</td>
<td width="50%"><img src="assets/readme/subwoofer.gif" width="100%" alt="Subwoofer mode on a red controller, going through the Punchy, Deep, Rumble and Clean presets"><br><b>Subwoofer</b><br>The bass of anything you play, tuned for the controller, with four presets. <b>Beat</b> and <b>Hybrid</b> add a tap for every drum hit.</td>
</tr>
<tr>
<td><img src="assets/readme/any-sound.gif" width="100%" alt="Any sound on a blue controller: the Music app is playing, and the mode changes from Subwoofer to Beat to Hybrid"><br><b>Any sound on your Mac</b><br>Spotify, Apple Music, YouTube or a film, felt while it plays. The bar shows what's playing and controls it.</td>
<td><img src="assets/readme/play-along.gif" width="100%" alt="Play along: notes coming down four lanes"><br><b>Play along</b><br>A rhythm game made from your own songs, with four buttons. Every note is really in the song.</td>
</tr>
</table>

## And more

<table>
<tr>
<td width="50%"><img src="assets/readme/triggers.gif" width="100%" alt="The controller from the side, its L2 and R2 triggers lit and pulsing on each kick"><br><b>Triggers that push back</b><br>L2 and R2 push on each downbeat, or build up before a drop and let go on it.</td>
<td width="50%"><img src="assets/readme/gyro.gif" width="100%" alt="A drawing of hands tilting a controller, and the 3D controller tilting the same way"><br><b>It moves when you move</b><br>The controller on screen turns and tilts with the one in your hands. <b>Hold still</b> keeps it face-on.</td>
</tr>
<tr>
<td><img src="assets/readme/lightbar.gif" width="100%" alt="The lightbar around the touchpad glowing brighter on each drum hit"><br><b>A lightbar that follows the music</b><br>Its colour and brightness follow the song's energy.</td>
<td><img src="assets/readme/themes.gif" width="100%" alt="The PalmSong window switching from dark to light and back"><br><b>Light and dark</b><br>Follows your Mac, or pick one under <b>Appearance</b> in Settings.</td>
</tr>
</table>

The controller is also a remote (see **Controls** below), and there's a menu-bar panel.

## Install

1. Download **PalmSong.zip** from [Releases](../../releases/latest), unzip it, and move **PalmSong** to **Applications**.
2. Open it, and plug in the controller with a USB-C cable. When macOS asks **Allow accessory to connect?**, click **Allow**. The app says **Haptics live**.
3. Click **Add folder** and pick your music, or drag files onto the window. MP3, FLAC, WAV, AIFF, ALAC, AAC and Ogg all work.
4. Press **⌘K**, pick a song, and press **Space**.
5. For Song mode, click **Download (157 MB)** in the Song panel, once. Each song is then prepared the first time you play it, in about 11 seconds for a 4-minute song.

To prepare your whole library ahead of time, press **Prepare all** in the Library.

<details>
<summary><b>Bluetooth</b></summary>

1. Unplug the controller and make sure it's off.
2. Hold **Create** (the small button left of the touchpad) and **PS** together until the light blinks fast.
3. On the Mac, open **System Settings → Bluetooth** and click **Connect** next to **DualSense Wireless Controller**. Next time, pressing **PS** is enough.
4. In PalmSong, click **Full screen** above the controller. macOS turns on Game Mode, and within a few seconds the app says **Haptics live**.

In a window it says **Simple rumble** instead: full haptics over Bluetooth need full screen, macOS 14 and Apple silicon. Plugging in the cable switches over by itself.

Pairing with the Mac makes the controller forget the PS5. To go back, plug it into the PS5 and press **PS**.
</details>

<details>
<summary><b>Any sound on your Mac</b> (macOS 14.2 or newer)</summary>

1. Click the round wave button, the last one in the bar at the bottom.
2. The first time, macOS asks whether PalmSong may record the sound of other apps. Click **Allow**. The sound is only turned into vibration; nothing is saved or sent.
3. Play something in any app. To follow one app only, click its name under **Listening to**.

If it says **No sound gets through**, click **Open System Settings**, go to **System Audio Recording** and turn on PalmSong.

Song mode needs the whole song in advance, so with other apps you feel Hybrid. Over Bluetooth, **Hold the sound back** delays the app's sound by 0.16 seconds so it lines up with what you feel.
</details>

<details>
<summary><b>Play along</b></summary>

1. Open **Play**, pick a song and a difficulty. Start with **Easy**.
2. Click **Start** or press ✕.
3. Press a button when its note reaches the bottom, and hold it for notes with a trail.

The buttons are **L2** (kick), **D-pad right** (the tune goes down), **□** (the tune goes up) and **R2** (snare). Extra presses cost nothing, and the game learns within about ten notes how early or late you press. **Options** pauses.
</details>

<details>
<summary><b>Controls</b></summary>

| On the controller | |
| --- | --- |
| ✕ | play or pause |
| L1, R1 | previous or next song |
| D-pad up, down | stronger or weaker |
| D-pad left, right | change the mode |

On the keyboard: **Space** plays or pauses, **⌘K** finds a song, **⌘1** to **⌘7** open the pages. The Mac's play keys work too.

**Flash on beats** makes the lightbar flash, which can cause seizures in some people. It's off until you turn it on, and PalmSong warns you first.
</details>

<details>
<summary><b>How Song mode works</b></summary>

[Spleeter](https://github.com/deezer/spleeter), a machine-learning model by Deezer, splits each song into voice, drums, bass and the rest, on your Mac. PalmSong then follows the singer's pitch, finds every kick and snare, and keeps the result, so a song is prepared only once (1 to 2 MB each).

- **Focus** lets you feel one part alone, in both hands.
- **Simple** or **Rich** sets how much detail you feel.
- You choose which hand gets the melody.
</details>

<details>
<summary><b>Privacy</b></summary>

PalmSong works offline. It goes online only to download the models you ask for (Song mode, writing lyrics, translation), once each, and to ask GitHub once a day whether there's a newer version, which you can turn off in Settings. Your music, your library and the sound of other apps never leave your computer.
</details>

## Building it yourself

Rust, Node and pnpm, then `pnpm install` and `pnpm tauri build`. [docs/DEVELOPING.md](docs/DEVELOPING.md) has the details, the `doctor` hardware tool and the tests. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) explains how it works inside.

## Support

If PalmSong means something to you, you can [buy me a coffee](https://buymeacoffee.com/emirertorer). The **Support** button at the bottom of the app's sidebar opens the same page.

## Credits

- Song mode uses [Spleeter](https://github.com/deezer/spleeter) by Deezer (MIT), in the ONNX form made by [Best-Practice](https://huggingface.co/Best-Practice/spleeter-4stems-onnx) (Apache-2.0). It's downloaded on first use, not bundled.
- Lyrics for songs without any are written with [whisper.cpp](https://github.com/ggml-org/whisper.cpp) and OpenAI's [Whisper](https://github.com/openai/whisper) models (both MIT), through [whisper-rs](https://github.com/tazz4843/whisper-rs). The model is downloaded only if you turn this on.
- Lyric translation uses [Opus-MT](https://github.com/Helsinki-NLP/Opus-MT) models by the University of Helsinki ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)), in the ONNX form made by [Xenova](https://huggingface.co/Xenova) and [onnx-community](https://huggingface.co/onnx-community), read with [tokenizers](https://github.com/huggingface/tokenizers) (Apache-2.0). Only the language you pick is downloaded.
- The 3D controller is based on "[Playstation 5 Dualsense](https://sketchfab.com/3d-models/playstation-5-dualsense-878c1f882808477ab81c2fe86d5a3936)" by [AHarmlessPotato](https://sketchfab.com/AHarmlessPotato) ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)). [The changes made](public/models/CREDITS.md).
- The top clip, the teaser and the clips under **And more** move to music written for PalmSong.
- The music in the mode clips is from [The Beautiful Machine](https://freemusicarchive.org/music/Josh_Woodward/The_Beautiful_Machine) by [Josh Woodward](https://joshwoodward.com) ([CC BY 4.0](https://creativecommons.org/licenses/by/4.0/)).
- The title is set in [Fraunces](https://fonts.google.com/specimen/Fraunces) (SIL OFL 1.1).

## Licence

MIT. See [LICENSE](LICENSE). PalmSong isn't affiliated with or endorsed by Sony. "DualSense" and "PlayStation" only say which controller it works with.
