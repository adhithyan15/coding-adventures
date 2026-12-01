# daw-eq-dynamics (C)

**DAW05 Studio 8-Band Parametric EQ, VCA/RMS Compressor, Brickwall Lookahead True-Peak Limiter, Noise Gate, and ITU-R BS.1770-4 Loudness Meter** — self-contained pure ISO C17 (zero `<math.h>` / `-lm`).

Faithful C17 implementation matching the Rust [`daw-eq-dynamics`](../../rust/daw-eq-dynamics) and `DAW05` specifications.

## Features

- **8-Band Parametric EQ (`daw_parametric_eq_t`)**: `Hpf`, `Lpf`, `Bandpass`, `Notch`, `Peaking`, `LowShelf`, `HighShelf` across both `ZdfSvf` and `BiquadDf2t` topologies with Jury + pole-radius stability checks (`|p| < 1`), Nyquist guard (`0 < freq_hz < 0.495 * fs`), `Q > 0`, bounded gain (`[-36, +36] dB`), and FTZ (`1e-30`).
- **VCA / RMS Compressor (`daw_compressor_t`)**: Peak or overflow-safe RMS detection, soft knee (`0..48 dB`), ratio (`1..100`), attack/release, makeup gain, optional external sidechain, lookahead (`0..50 ms`), and linked/unlinked detection.
- **Brickwall Lookahead Limiter (`daw_lookahead_limiter_t`)**: Bounded lookahead (`0..50 ms`), ceiling (`-60..0 dBFS`), 4x polyphase lookahead envelope with monotonic deque, and closed-form true-peak ceiling enforcement (`post.true_peak <= ceiling_linear + 1e-9`).
- **Noise Gate (`daw_noise_gate_t`)**: Threshold, ratio, hysteresis, attack/hold/release state machine, floor/range (`-120..0 dB`), and optional external sidechain.
- **ITU-R BS.1770-4 Loudness Meter (`daw_loudness_meter_t`)**: Exact 48 kHz and bilinear-warped general-rate K-weighting, 400 ms momentary, 3 s short-term, O(1)-memory gated integrated LUFS, RMS, and 4x polyphase true-peak.
- **Zero-CVE & Family-1 Hardened**: Non-NULL, enum-domain, cap, and aliasing validation before scans; checked `size_t` math; volatile zero-on-free with idempotent `*_destroy(&ptr)` NULL-ing; transactional `process_block` APIs; `< 16 KiB` stack frames.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
