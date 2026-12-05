# daw-mixer (C)

**Studio Mixer, Acyclic Bus Routing, Sample-Accurate Automation & True-Peak Safety Limiter** — self-contained pure ISO C17 (zero `<math.h>` / `-lm`).

Faithful C17 implementation matching the Rust [`daw-mixer`](../../rust/daw-mixer) (`DAW02`) specification and warrant.

## Features

- **Multichannel `AudioBlock` (`daw_mix_audio_block_t`)**: Planar channel-major `double` buffers bounded by `DAW_MIX_MAX_CHANNELS` (`16`), `DAW_MIX_MAX_BLOCK_FRAMES` (`65536`), `DAW_MIX_MIN_SAMPLE_RATE_HZ` (`1.0`), and `DAW_MIX_MAX_SAMPLE_RATE_HZ` (`384000.0`), with checked `size_t` sizing (`CWE-190`) and safe `float` / `int16_t` narrowing (`CWE-681`).
- **Channel Strips (`daw_mix_channel_strip_t`)**: Linear and dBFS gain (`[-144.0, +24.0]` dB / `[0.0, 16.0]` linear), Mute, Exclusive & Multi Solo modes, polarity invert, `-3 dB` constant-power stereo/multichannel panning, and pre/post-fader `AuxSend`s.
- **Acyclic Bus Routing (`daw_mix_studio_mixer_t`)**: Up to `DAW_MIX_MAX_BUSES` (`32`) buses, `DAW_MIX_MAX_STRIPS` (`128`) strips, and `DAW_MIX_MAX_SENDS` (`256`) aux sends with iterative Kahn topological sort (`CWE-674` / `CWE-835`) and atomic cycle rejection.
- **Sample-Accurate Automation (`daw_mix_automation_lane_t`)**: Up to `DAW_MIX_MAX_AUTOMATION_POINTS` (`65536`) monotonic breakpoints with `Step`, `Linear`, and `Exponential` segments.
- **Metering & True-Peak Limiter (`daw_mix_meter_measure_block`, `daw_mix_safety_limiter_t`)**: Sample Peak, overflow-safe RMS, 4x polyphase True-Peak metering, and lookahead / instantaneous brickwall limiting with FTZ (`1.0e-30`) flushing.
- **Zero-CVE & Family-1 hardened**: pre-flight pointer/enum/bounds validation before element scans, aliasing rejection, volatile zero-on-free with idempotent `NULL`ing, and heap-allocated state keeping stack frames well under 16 KiB.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
