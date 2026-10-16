# DualSense USB protocol notes

Everything here is derived from three open-source implementations. Nothing is guessed; where sources disagree, the choice is noted.

| Ref | Source |
| --- | --- |
| [LNX] | Linux kernel, `drivers/hid/hid-playstation.c` (git.kernel.org, torvalds/linux master, fetched 2026-10-16) |
| [SDL] | SDL3, `src/joystick/hidapi/SDL_hidapi_ps5.c` (libsdl-org/SDL main, fetched 2026-10-16) |
| [DSC] | `dualsensectl` by nowrep, `main.c` (github.com/nowrep/dualsensectl, fetched 2026-10-16) |
| [MLQ] | moonlight-qt PR #250 "render physical DualSense haptics on macOS" (github.com/qiin2333/moonlight-qt/pull/250) |
| [KTY] | KytyPS5 PR #843 "play DualSense haptics from vibration audio ports" (github.com/KytyPS5/KytyPS5/pull/843) |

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
* The audio device does not exist over Bluetooth ([KTY]). Bluetooth haptics need a different, undocumented HID audio report, which is out of scope here.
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

## Bluetooth (for a future transport)

Report 0x31, byte 1 = sequence number in the high nibble, byte 2 = tag 0x10, then the same 47-byte common block. The last 4 bytes are a CRC32 over `0xA2` + the report ([LNX], [SDL]).
