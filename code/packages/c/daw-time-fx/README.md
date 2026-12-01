# daw-time-fx (C)

**DAW06 — Studio Time & Modulation FX** — self-contained pure ISO C17 (zero `<math.h>` / `-lm`).

Faithful C17 implementation matching the Rust [`daw-time-fx`](../../rust/daw-time-fx) and C++ [`daw-time-fx`](../../cpp/daw-time-fx) contracts.

## Features

- **Modulated Stereo & Ping-Pong Tape Delay (`daw_tape_delay_t`)**: 4-point cubic Hermite fractional delay interpolation up to `10.0 s`, bounded feedback (`|g| <= 0.995`) with passive energy decay, LFO wow/flutter modulation, 1-pole damping lowpass, soft `tanh` saturation, and FTZ.
- **Multi-Voice Chorus (`daw_chorus_t`)**: Up to `8` LFO-modulated cubic-Hermite delay taps per channel with phase spread, bounded feedback, overflow-safe voice averaging, and FTZ.
- **Through-Zero Flanger (`daw_flanger_t`)**: Dual delay lines (reference + modulated) crossing smoothly through zero relative delay with polarity inversion, bounded feedback, and FTZ.
- **All-Pass Phaser (`daw_phaser_t`)**: Up to `16` cascaded 1st-order bilinear all-pass stages, exponential LFO sweep strictly below Nyquist (`< 0.495 * sr`), bounded feedback, and FTZ.
- **Algorithmic Reverb (`daw_fdn_reverb_t`)**: 8-channel unitary Hadamard/Householder Feedback Delay Network with mutually prime delay lengths scaled by sample rate and room size, bounded RT60 decay and damping, proved Lyapunov energy decay, optional pre-delay, and FTZ.
- **Zero-CVE & Family-1 hardened**: pre-flight pointer, enum, capacity, and channel-aliasing checks before scans; checked `size_t` arithmetic; volatile zero-on-free (`volatile unsigned char *`) with idempotent `NULL`-ing destructors; transactional fail-closed `process_block`; and pure IEEE-754 math helpers.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
