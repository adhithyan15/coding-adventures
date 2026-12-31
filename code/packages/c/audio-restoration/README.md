# audio-restoration (C)

**Audio Restoration Suite** — pure ISO C17 (`-std=c17 -pedantic-errors -Wconversion -Wframe-larger-than=16384`), zero runtime dependencies (zero `<math.h>` / `-lm`), `capabilities: []`.

Faithful C17 implementation matching the Rust [`audio-restoration`](../../rust/audio-restoration) (`AUD03`) specification and [`audio-restoration.warrant`](audio-restoration.warrant).

## Features

- **Spectral Noise Reduction (`ar_spectral_denoiser_t`)**: Self-contained iterative radix-2 FFT/IFFT (`[64, 8192]`), strided-median + mean noise profile capture, Ephraim-Malah decision-directed Wiener gain (`[0, 48]` dB), triangular frequency smoothing (`0..=15` bins), and safe COLA synthesis (`AR_COLA_NORM_FLOOR = 1.0e-3`).
- **De-Click / De-Pop & De-Crackle (`ar_declicker_t`)**: `O(N)` circular sliding-window `med_slope` + two-pointer MAD impulse detector (`[5, 65]`) with overshoot-clamped cubic Hermite / linear interpolation (`<= 128`), plus De-Crackle mode/suppression for dense micro-impulses.
- **De-Clip (`ar_declipper_t`)**: Contiguous same-sign dome cubic Hermite reconstruction (`<= 128`) with boundary slope clamping and optional `gain_headroom_db`.
- **Harmonic De-Hummer (`ar_dehummer_t`)**: 50/60 Hz harmonic DFII-T RBJ notch cascade (`1..=10`) with Jury stability triangle and exact pole-radius `< 1.0` verification.
- **Split-Band De-Esser (`ar_deesser_t`)**: Pole-checked LR4 complementary crossover + RBJ bandpass sibilance detector (`[2000, 12000]` Hz, `< 0.495 * fs`) + EMA RMS envelope attenuation.
- **DC Offset Removal (`ar_dc_remover_t`, `ar_remove_dc_mean`)**: Passive 1-pole DC blocker (`R in [0.95, 0.9999]`) and Neumaier-compensated mean subtraction.
- **Phase Repair (`ar_phase_repair_t`)**: Per-channel polarity inversion, integer + Thiran fractional delay alignment, pole-checked 2nd-order all-pass phase rotation, and bounded cross-correlation alignment (`ar_estimate_channel_phase_alignment`).
- **Unified `ar_restoration_chain_t` & 15 Warrant Ops (`ar_warrant_*`)**: Composable multi-channel pipeline (`1..=16` channels, `<= 16` stages) with shared `ar_work_budget_t` (`268,435,456` units) and atomic error rollback.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
