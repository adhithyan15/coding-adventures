# audio-restoration (C++)

**Audio Restoration Suite** — header-only pure ISO C++17 (`-std=c++17 -pedantic-errors -Wconversion -Wframe-larger-than=16384`), zero runtime dependencies (zero `<cmath>` / `-lm`), `capabilities: []`, in `namespace ca::audio_restoration`.

Faithful C++17 implementation matching the Rust [`audio-restoration`](../../rust/audio-restoration) (`AUD03`) specification and [`audio-restoration.warrant`](audio-restoration.warrant).

## Features

- **`SpectralDenoiser`**: Self-contained iterative radix-2 FFT/IFFT (`[64, 8192]`), strided-median + mean noise profile capture, Ephraim-Malah decision-directed Wiener gain (`[0, 48]` dB), triangular frequency smoothing (`0..=15` bins), and safe COLA synthesis (`COLA_NORM_FLOOR = 1.0e-3`).
- **`DeClicker` & De-Crackle**: `O(N)` circular sliding-window `med_slope` + MAD impulse detector (`[5, 65]`) with overshoot-clamped cubic Hermite / linear interpolation (`<= 128`), plus `DeClickMode::DeCrackle` / `crackle_suppression` for dense micro-impulses.
- **`DeClipper`**: Contiguous same-sign dome cubic Hermite reconstruction (`<= 128`) with boundary slope clamping and optional `gain_headroom_db`.
- **`DeHummer`**: 50/60 Hz harmonic DFII-T RBJ notch cascade (`1..=10`) with Jury stability triangle and exact pole-radius `< 1.0` verification.
- **`DeEsser`**: Pole-checked LR4 complementary crossover + RBJ bandpass sibilance detector (`[2000, 12000]` Hz, `< 0.495 * fs`) + EMA RMS envelope attenuation.
- **`DcRemover` & `remove_dc_mean`**: Passive 1-pole DC blocker (`R in [0.95, 0.9999]`) and Neumaier-compensated mean subtraction.
- **`PhaseRepair`**: Per-channel polarity inversion, integer + Thiran fractional delay alignment, pole-checked 2nd-order all-pass phase rotation, and bounded cross-correlation alignment (`estimate_channel_phase_alignment`).
- **`RestorationChain` & 15 Warrant Ops (`warrant::*`)**: Composable multi-channel pipeline (`1..=16` channels, `<= 16` stages) with shared `WorkBudget` (`268,435,456` units) and atomic error rollback.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
