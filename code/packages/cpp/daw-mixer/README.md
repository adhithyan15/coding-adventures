# daw-mixer (C++)

**Studio Mixer, Acyclic Bus Routing, Sample-Accurate Automation & True-Peak Safety Limiter** — header-only, self-contained pure ISO C++17 (zero `<cmath>` / `-lm`) in namespace `ca::daw_mixer`.

Faithful C++17 implementation matching the Rust [`daw-mixer`](../../rust/daw-mixer) (`DAW02`) specification and warrant.

## Features

- **Multichannel `AudioBlock`**: Planar channel-major `double` buffers bounded by `MAX_CHANNELS` (`16`), `MAX_BLOCK_FRAMES` (`65536`), `MIN_SAMPLE_RATE_HZ` (`1.0`), and `MAX_SAMPLE_RATE_HZ` (`384000.0`), with checked `std::size_t` sizing (`CWE-190`) and safe `float` / `std::int16_t` narrowing (`CWE-681`).
- **Channel Strips (`ChannelStrip`)**: Linear and dBFS gain (`[-144.0, +24.0]` dB / `[0.0, 16.0]` linear), Mute, `SoloMode::Exclusive` & `SoloMode::Multi`, polarity invert, `-3 dB` constant-power stereo/multichannel panning, and pre/post-fader `AuxSend`s.
- **Acyclic Bus Routing (`StudioMixer`)**: Up to `MAX_BUSES` (`32`) buses, `MAX_STRIPS` (`128`) strips, and `MAX_SENDS` (`256`) aux sends with iterative Kahn topological sort (`CWE-674` / `CWE-835`) and atomic cycle rejection.
- **Sample-Accurate Automation (`AutomationLane`)**: Up to `MAX_AUTOMATION_POINTS` (`65536`) monotonic breakpoints with `AutomationCurve::Step`, `Linear`, and `Exponential` interpolation.
- **Metering & True-Peak Limiter (`MeterDetector`, `SafetyLimiter`)**: Sample Peak, overflow-safe RMS, 4x polyphase True-Peak metering, and lookahead / instantaneous brickwall limiting with FTZ (`1.0e-30`) flushing.
- **Zero-CVE & Family-1 hardened**: pre-flight bounds and enum validation before element scans, aliasing rejection, `<= FLT_MAX` narrowing guards, and heap-allocated state keeping stack frames well under 16 KiB.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
