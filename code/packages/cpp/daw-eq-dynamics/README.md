# daw-eq-dynamics (C++)

**DAW05 Studio 8-Band Parametric EQ, VCA/RMS Compressor, Brickwall Lookahead True-Peak Limiter, Noise Gate, and ITU-R BS.1770-4 Loudness Meter** — header-only, self-contained pure ISO C++17 (zero `<cmath>` / `-lm`) in namespace `ca::daw_eq_dynamics`.

Faithful C++17 implementation matching the Rust [`daw-eq-dynamics`](../../rust/daw-eq-dynamics) and `DAW05` specifications.

## Features

- **8-Band Parametric EQ (`ParametricEq`)**: `Hpf`, `Lpf`, `Bandpass`, `Notch`, `Peaking`, `LowShelf`, `HighShelf` across `ZdfSvf` and `BiquadDf2t` topologies with Jury + pole-radius stability checks (`|p| < 1`), Nyquist guard (`0 < freq_hz < 0.495 * fs`), `Q > 0`, bounded gain (`[-36, +36] dB`), and FTZ (`1e-30`).
- **VCA / RMS Compressor (`Compressor`)**: Peak or overflow-safe RMS detection, soft knee (`0..48 dB`), ratio (`1..100`), attack/release, makeup gain, optional external sidechain, lookahead (`0..50 ms`), and linked/unlinked detection.
- **Brickwall Lookahead Limiter (`LookaheadLimiter`)**: Bounded lookahead (`0..50 ms`), ceiling (`-60..0 dBFS`), 4x polyphase lookahead envelope with monotonic `std::deque`, and closed-form true-peak ceiling enforcement (`post.true_peak <= ceiling_linear + 1e-9`).
- **Noise Gate (`NoiseGate`)**: Threshold, ratio, hysteresis, attack/hold/release state machine, floor/range (`-120..0 dB`), and optional external sidechain.
- **ITU-R BS.1770-4 Loudness Meter (`LoudnessMeter`)**: Exact 48 kHz and bilinear-warped general-rate K-weighting, 400 ms momentary, 3 s short-term, O(1)-memory gated integrated LUFS, RMS, and 4x polyphase true-peak.
- **Zero-CVE & Family-1 Hardened**: Non-NULL, enum-domain, cap, and aliasing validation before scans; checked `std::size_t` math; heap-allocated large buffers (`< 16 KiB` stack frames); volatile zero-on-destroy; transactional `process_block` APIs.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
