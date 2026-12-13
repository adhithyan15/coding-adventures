# synth-physical-granular (C++)

**SYN03 — Physical Modeling & Granular Synthesis** — header-only pure ISO C++17 (`ca::synth_physical_granular`, zero `<cmath>` / `-lm`).

Faithful C++17 implementation matching the Rust [`synth-physical-granular`](../../rust/synth-physical-granular) and C [`synth-physical-granular`](../../c/synth-physical-granular) contracts.

## Features

- **Extended Karplus-Strong Plucked String (`KarplusStrongString`, `KarplusStrongConfig`)**: 1st-order Thiran allpass (`|c| <= 1/3`) and 4-point centered cubic Lagrange fractional delay tuning, bridge 1-pole lowpass damping (`|g| < 1.0`) with proved passive Lyapunov energy decay (`total_energy_sq()`), pick-position comb filter (`0.0..=1.0`), and continuous *meend* / pitch-bend glides.
- **Bidirectional Digital Waveguide (`BidirectionalWaveguide`, `BidirectionalWaveguideConfig`)**: Coupled right-going and left-going traveling waves with nut (`|r_nut| <= 1.0`) and damped bridge (`|g_bridge| < 1.0`) reflections, fractional delay tuning, pick & pickup positions, *meend* glides, and Lyapunov energy tracking.
- **Modal Body Resonator Bank (`ModalResonator`, `ModalMode`)**: Up to `MAX_MODES = 64` coupled 2-pole conjugate resonators (`|p_i| < 1.0`), Nyquist guard (`< 0.495 * sr`), bounded T60 decay (`1e-4..=60.0 s`), strict per-sample energy decay, and FTZ (`1e-30`).
- **Granular Cloud Synthesizer (`GranularSynth`, `GranularConfig`, `GrainWindow`, `GrainInterpolation`)**: Bounded grain pool (`MAX_GRAINS = 128`) and mono source buffer (`MAX_SOURCE_SAMPLES = 16_777_216`), Hann / Tukey / Gaussian windows, linear and overflow-safe cubic Hermite interpolation, deterministic `SplitMix64` jitter, and equal-power overlap-normalized stereo output.
- **Zero-CVE hardened**: Rule-of-5 with `static_assert(std::is_nothrow_move_constructible_v<...>)`, volatile zero-on-free `noexcept` destructors, pre-flight pointer/enum/bounds/`uintptr_t` overlap checks, subnormal rejection (`< 1e-30`) in positive validators, checked `std::size_t` arithmetic, strict transactional atomicity, and pure IEEE-754 math helpers.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
