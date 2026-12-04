# DualSense protocol notes

Everything here is derived from open-source implementations. Nothing is guessed; where sources disagree, the choice is noted.

| Ref | Source |
| --- | --- |
| [LNX] | Linux kernel, `drivers/hid/hid-playstation.c` (git.kernel.org, torvalds/linux master, fetched 2026-10-16) |
| [SDL] | SDL3, `src/joystick/hidapi/SDL_hidapi_ps5.c` (libsdl-org/SDL main, fetched 2026-10-16) |
| [DSC] | `dualsensectl` by nowrep, `main.c` (github.com/nowrep/dualsensectl, fetched 2026-10-16) |
| [MLQ] | moonlight-qt PR #250 "render physical DualSense haptics on macOS" (github.com/qiin2333/moonlight-qt/pull/250) |
| [KTY] | KytyPS5 PR #843 "play DualSense haptics from vibration audio ports" (github.com/KytyPS5/KytyPS5/pull/843) |
| [SAX] | SAxense by Egor Vorontsov, MPL-2.0, https://apps.sdore.me/SAxense: the first to work out the Bluetooth voice coil report |
| [DSD] | DS5Dongle by awalol, MIT (github.com/awalol/DS5Dongle) |

The encoders live in `crates/dualsense/src/protocol.rs` and `triggers.rs`, and their unit tests check them against these tables.

## Device IDs

| | VID | PID |
| --- | --- | --- |
| DualSense | 0x054C | 0x0CE6 |
| DualSense Edge | 0x054C | 0x0DF2 |

[LNX] `USB_DEVICE_ID_SONY_PS5_CONTROLLER(_2)`, [SDL] `USB_PRODUCT_SONY_DS5(_EDGE)`.

## Reports

| Report | ID | Size (incl. ID) | Ref |
| --- | --- | --- | --- |
| Input, USB | 0x01 | 64 | [LNX] `DS_INPUT_REPORT_USB(_SIZE)` |
| Input, Bluetooth | 0x31 | 78 | [LNX] |
| Output, USB | 0x02 | 48 (SDL) / 63 (Linux) | [SDL] `report_size = 48`, [LNX] `DS_OUTPUT_REPORT_USB_SIZE 63` |
| Output, Bluetooth | 0x31 | 78 + CRC32 | [LNX], [SDL] |
| Feature: calibration | 0x05 | 41 | [LNX] |
| Feature: pairing info (BT MAC) | 0x09 | 20 | [LNX], [SDL] serial number |
| Feature: firmware info | 0x20 | 64 | [LNX] `dualsense_get_firmware_info` |

We write 48-byte USB output reports, as SDL does: the report ID followed by the 47-byte common block. Linux pads to 63 with 15 reserved bytes, and both are accepted.

### Input report 0x01 (offsets after the report ID)

From [LNX] `struct dualsense_input_report` (with `static_assert(size == 63)`) and [SDL] `PS5StatePacket_t`.

| Offset | Field |
| --- | --- |
| 0, 1 | left stick X, Y |
| 2, 3 | right stick X, Y |
| 4 | L2 analog |
| 5 | R2 analog |
| 6 | sequence number |
| 7 | buttons0: hat (bits 0–3, 8 = released), square 4, cross 5, circle 6, triangle 7 |
| 8 | buttons1: L1 0, R1 1, L2 2, R2 3, Create 4, Options 5, L3 6, R3 7 |
| 9 | buttons2: PS 0, touchpad 1, mic mute 2 |
| 10 | buttons3 (Edge: Fn1 4, Fn2 5, paddles 6, 7) |
| 15–20 | gyro x, y, z (le16) |
| 21–26 | accel x, y, z (le16) |
| 27–30 | sensor timestamp (le32, 1/3 µs units per [LNX]) |
| 32–39 | two touch points |
| 52 | status0: battery level 0–10 (bits 0–3), charging state (bits 4–7: 0 discharging, 1 charging, 2 full, other = error) |
| 53 | status1: headphone 0, mic 1, mic muted 2; bit 3 = USB data connection ([SDL] comment `0x08 = USB`) |

Battery percent = `min(level * 10 + 5, 100)`, or 100 when full ([LNX] `dualsense_parse_report`).

### Output common block (47 bytes; USB report byte = offset + 1)

Field names come from [LNX] and [DSC]. [SDL] `DS5EffectsState_t` has the same offsets.

| Off | Field | Notes |
| --- | --- | --- |
| 0 | valid_flag0 | b0 compatible vibration, b1 haptics select, b2 right trigger, b3 left trigger, b4 headphone vol, b5 speaker vol, b6 mic vol, b7 audio control |
| 1 | valid_flag1 | b0 mic-mute LED, b1 power-save control, b2 lightbar, b3 release LEDs, b4 player LEDs, b5 haptic low-pass, b6 vibration attenuation, b7 audio control 2 |
| 2 | motor_right | rumble emulation |
| 3 | motor_left | rumble emulation |
| 4 | headphone volume (0–0x7f) | |
| 5 | speaker volume | Linux uses 0x64; accepted range seems 0x3d..0x64 |
| 6 | mic volume (0–0x40) | |
| 7 | audio_flags | output path in bits 4–5 (0: L/R to headphone, 3: R to speaker) |
| 8 | mute button LED | |
| 9 | power_save_control | b0 touch, b1 motion, b2 **haptics**, b3 audio, b4 mic mute, b5 speaker mute, b6 headphone mute, b7 **haptics mute** ([DSC]) |
| 10 | right trigger mode | |
| 11–20 | right trigger params | |
| 21 | left trigger mode | |
| 22–31 | left trigger params | |
| 32–35 | host timestamp | |
| 36 | reduce_motor_power | bits 0–2 haptic/rumble attenuation, bits 4–6 trigger attenuation ([DSC] `command_vibration_attenuation`) |
| 37 | audio_flags2 | bits 0–2 speaker pre-gain |
| 38 | valid_flag2 | b0 LED brightness, b1 lightbar setup, b2 compatible vibration v2 |
| 39 | haptics_flags | b0 low-pass filter |
| 41 | lightbar_setup | b1 = fade the firmware light out (take control) |
| 42 | LED brightness | 0 high, 1 medium, 2 low |
| 43 | player LEDs | bits 0–4 |
| 44–46 | lightbar R, G, B | |

## Haptics

### Audio haptics (the HD path)

* Over USB the controller is also a USB Audio Class device. macOS exposes it as "DualSense Wireless Controller" with **4 output channels at 48 kHz, 32-bit float**: channels 1–2 go to the headset/speaker and channels 3–4 to the left/right voice coils ([MLQ] log line: "DualSense Wireless Controller (48 kHz, 4 ch, 32-bit float)"). Windows and Linux show the same 4-channel layout ([KTY], PipeWire "Analog Surround 4.0").
* The audio device does not exist over Bluetooth ([KTY]). Bluetooth haptics use a different HID report; see [Bluetooth](#bluetooth).
* **Enabling it:** the voice coils play the audio stream unless rumble emulation is selected. SDL sets valid_flag0 bit 1 whenever it rumbles, with the comment "Disable audio haptics", and documents that "leaving emulated rumble bits off will restore audio haptics". To be safe we also send `valid_flag1.b1` (power-save control) with `power_save_control = 0`, which clears the haptics power-save bit (b2) and the haptics mute bit (b7) from [DSC], and we set attenuation to 0. This "audio haptics" report is sent on connect and re-sent every second, so anything that switches the controller to rumble (another app, the system game-controller service) is undone within a second.
* Optional: the firmware haptic low-pass filter (`valid_flag1.b5` + `haptics_flags.b0`). Off by default; there's a switch on the Diagnostics page.

### Rumble emulation (fallback path)

`valid_flag0.b1` (haptics select) plus either `valid_flag0.b0` (v1) or `valid_flag2.b2` (v2, firmware update version ≥ 0x0224 per [SDL]; Linux uses ≥ 2.21), with motor values in bytes 2/3. The firmware turns the two motor levels into voice-coil vibration. It's coarse, but it works without the audio device and over Bluetooth. We drive it with the haptic signal's envelope at 100–250 Hz.

## Adaptive triggers

Mode byte plus 10 parameter bytes per trigger. Enable with `valid_flag0.b2` (right) and `b3` (left). Encoders from [DSC]:

| Mode | Value | Params |
| --- | --- | --- |
| off | 0x05 | — |
| feedback | 0x21 | active-zone mask (10 bits, LE) + 3-bit strength per zone (strength − 1) packed LE |
| weapon | 0x25 | start/stop zone bits, strength − 1 |
| vibration | 0x26 | same packing as feedback, frequency in param 8 |

## Lightbar

Over USB the lightbar starts off. [LNX] `dualsense_reset_leds` sends `valid_flag2.b1` + `lightbar_setup = 0x02` (fade out) once before programming colours, and we do the same on connect.

## Bluetooth

**Status: works from macOS in Game Mode, tried on one DualSense (firmware update 0x0630) and an M-series Mac with macOS 26.5.** Only `doctor bt` uses it; the app is USB only. The code is in `crates/dualsense/src/bt.rs` and `crates/engine/src/bt.rs`. We used the facts below and no code from [SAX] or [DSD].

### State and input

Report 0x31, byte 1 = sequence number in the high nibble, byte 2 = tag 0x10, then the same 47-byte common block. The last 4 bytes are a CRC32 over `0xA2` + the report ([LNX], [SDL]).

The short input reports a controller sends after connecting have no motion data. Reading feature report 0x05 switches it to the full input report 0x31, which is the USB layout moved one byte along ([LNX], [SDL]).

### Voice coil samples

Report 0x32, 142 bytes with the ID and the CRC ([SAX], [DSD]):

| Byte | Value |
| --- | --- |
| 0 | 0x32 |
| 1 | sequence number in the high nibble |
| 2–3 | 0x91, 4: a settings block of 4 bytes follows |
| 4 | 0x66 |
| 5–6 | buffer setting, 16 to 127. DS5Dongle uses 48 |
| 7 | frame counter |
| 8–9 | 0x92 for one frame or 0xD2 for two, then 64: bytes per frame |
| 10–137 | samples: left, right, left, right…, signed 8-bit |
| 138–141 | CRC32 over `0xA2` + the report |

* The rate is 3 kHz, so a frame is 32 samples per hand (10.67 ms). Everything up to about 1 kHz survives, and our signals end below that.
* Two frames fill the report exactly. The report is the same size either way, so that halves the messages.
* Report 0x33 (206 bytes) has room for two frames plus a block `0x90, 47` with the common state block. We use it so a light change doesn't need its own message. The one sent so far didn't disturb the vibration. Whether its state block was used is not confirmed.
* The controller only plays on while more comes in. If the messages stop right after a sound, its last part stays inside and comes out in front of the next sound. We send 130 ms of silence after a sound, and send pauses of up to a second as silence.
* **Don't try other block layouts.** Two haptics blocks in one report 0x35 (334 bytes) were followed by a controller that ignored every button, with its light still on, until its reset button was pressed.

### How much macOS lets through

macOS talks to a Bluetooth controller at fixed moments (sniff mode). `log show --info --debug --predicate 'process == "bluetoothd"'` shows the interval and every report. Measured with `doctor bt limits`:

| | Normal | Game Mode |
| --- | --- | --- |
| Interval in the log | 15 ms | not read; twice as many reports arrive |
| Input reports per second | 62 | 128 to 130 |
| 78-byte messages per second | 60 to 63 | 130 to 132 |
| 142-byte messages per second | 32 to 33 | 64 |

* These fit one packet of at most 83 bytes per moment: 78 bytes plus 5 of wrapping fill one, and 142 bytes take two. Bigger reports don't help: up to 526 bytes, it's always 4.3 to 5.3 kB per second.
* The voice coil signal needs 47 messages of 142 bytes per second. So it works in Game Mode, and without it about a third gets lost.
* Game Mode needs macOS 14, Apple silicon, an app with a games category and `LSSupportsGameMode`, and that app full screen and in front. `tools/gamemode` is a window that does only that.
