# daw-time-fx (C++)

**DAW06 — Studio Time & Modulation FX** — header-only, self-contained pure ISO C++17 (zero `<cmath>` / `-lm`) in namespace `ca::daw_time_fx`.

Faithful C++17 implementation matching the Rust [`daw-time-fx`](../../rust/daw-time-fx) and C [`daw-time-fx`](../../c/daw-time-fx) contracts.

## Features

- **Modulated Stereo & Ping-Pong Tape Delay (`TapeDelay`, `TapeDelayConfig`, `DelayMode`)**: 4-point cubic Hermite fractional delay interpolation up to `10.0 s`, bounded feedback (`|g| <= 0.995`) with passive energy decay, LFO wow/flutter modulation, 1-pole damping lowpass, soft `tanh` saturation, and FTZ.
- **Multi-Voice Chorus (`Chorus`, `ChorusConfig`)**: Up to `8` LFO-modulated cubic-Hermite delay taps per channel with phase spread, bounded feedback, overflow-safe voice averaging, and FTZ.
- **Through-Zero Flanger (`ThroughZeroFlanger`, `ThroughZeroFlangerConfig`)**: Dual delay lines (reference + modulated) crossing smoothly through zero relative delay with polarity inversion, bounded feedback, and FTZ.
- **All-Pass Phaser (`Phaser`, `PhaserConfig`)**: Up to `16` cascaded 1st-order bilinear all-pass stages, exponential LFO sweep strictly below Nyquist (`< 0.495 * sr`), bounded feedback, and FTZ.
- **Algorithmic Reverb (`FdnReverb`, `FdnReverbConfig`, `FdnMatrix`)**: 8-channel unitary Hadamard/Householder Feedback Delay Network with mutually prime delay lengths scaled by sample rate and room size, bounded RT60 decay and damping, proved Lyapunov energy decay, optional pre-delay, and FTZ.
- **Zero-CVE & Family-1 hardened**: pre-flight pointer, enum, capacity, and channel-aliasing checks before scans; checked `std::size_t` arithmetic; volatile zero-on-free (`volatile unsigned char*`) destructors; strict transactional fail-closed `process_block`; and pure IEEE-754 math helpers.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
