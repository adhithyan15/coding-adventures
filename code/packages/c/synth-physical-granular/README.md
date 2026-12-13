# synth-physical-granular (C)

**SYN03 — Physical Modeling & Granular Synthesis** — self-contained pure ISO C17 (zero `<math.h>` / `-lm`).

Faithful C17 implementation matching the Rust [`synth-physical-granular`](../../rust/synth-physical-granular) and C++ [`synth-physical-granular`](../../cpp/synth-physical-granular) contracts.

## Features

- **Extended Karplus-Strong Plucked String (`spg_karplus_strong_t`)**: 1st-order Thiran allpass (`|c| <= 1/3`) and 4-point centered cubic Lagrange fractional delay tuning, bridge 1-pole lowpass damping (`|g| < 1.0`) with proved passive Lyapunov energy decay (`total_energy_sq`), pick-position comb filter (`0.0..=1.0`), and continuous *meend* / pitch-bend glides.
- **Bidirectional Digital Waveguide (`spg_bidirectional_waveguide_t`)**: Coupled right-going and left-going traveling waves with nut (`|r_nut| <= 1.0`) and damped bridge (`|g_bridge| < 1.0`) reflections, fractional delay tuning, pick & pickup positions, *meend* glides, and Lyapunov energy tracking.
- **Modal Body Resonator Bank (`spg_modal_resonator_t`)**: Up to `MAX_MODES = 64` coupled 2-pole conjugate resonators (`|p_i| < 1.0`), Nyquist guard (`< 0.495 * sr`), bounded T60 decay (`1e-4..=60.0 s`), strict per-sample energy decay, and FTZ (`1e-30`).
- **Granular Cloud Synthesizer (`spg_granular_synth_t`)**: Bounded grain pool (`MAX_GRAINS = 128`) and mono source buffer (`MAX_SOURCE_SAMPLES = 16_777_216`), Hann / Tukey / Gaussian windows, linear and overflow-safe cubic Hermite interpolation, deterministic `SplitMix64` jitter, and equal-power overlap-normalized stereo output.
- **Zero-CVE hardened**: pre-flight pointer/enum/bounds/overlap checks (`uintptr_t`), subnormal rejection (`< 1e-30`) in positive validators, checked `size_t` arithmetic, volatile zero-on-free (`volatile unsigned char *`) with idempotent `NULL`-ing destructors, strict transactional `process_block` / `render_block` atomicity, and pure IEEE-754 math helpers.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
