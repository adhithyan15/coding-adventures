# Changelog

All notable changes to the `audio-restoration` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-23

### Added
- Initial pure, `#![forbid(unsafe_code)]`, zero-capability (`capabilities: []`) implementation of `AUD03`:
  - `SpectralDenoiser`: bounded STFT noise profile capture (`capture_noise_profile` using `dsp-stft` / `dsp-fft`), Ephraim-Malah decision-directed MMSE / Wiener spectral gain (`reduction_db in [0.0, 48.0]`), triangular frequency smoothing (`<= 15` bins), and `COLA_NORM_FLOOR = 1.0e-3`.
  - `DeClicker`: `O(N)` `VecDeque`-backed sliding-window median/MAD impulse detector + overshoot-clamped cubic Hermite / linear interpolation (`<= MAX_CLICK_RUN = 128`, zero `Vec::drain` memmove).
  - `DeClipper`: same-sign peak clipping threshold detector (`threshold in [0.1, 1.0]`) + bounded cubic Hermite peak reconstruction (`<= MAX_CLIP_RUN = 128`), guaranteeing finite outputs on all-clipped and flat-zero inputs.
  - `DeHummer`: self-contained pole-checked 2nd-order DFII-T RBJ notch cascade (`50.0` / `60.0` Hz + `1..=10` harmonics below Nyquist, strictly `|p| < 1.0`, zero `dsp-filters/` dependency).
  - `DeEsser`: self-contained pole-checked 4th-order Linkwitz-Riley (`LR4 = LP_2^2, HP_2^2`, `low_band + gain * high_band`) crossover + RBJ bandpass sibilance detector (`[2000.0, 12000.0]` Hz) + smooth `f64` EMA RMS envelope gain reduction (`ratio in [1.0, 20.0]`, bounded attack/release).
  - `DcRemover`: self-contained passive 1-pole DC blocker (`R in [0.95, 0.9999]`) + Neumaier-compensated offline `remove_dc_mean` / `remove_dc_mean_inplace`.
  - `RestorationChain`: composable `1..=16` channel processing chain (`MAX_INPUT_FRAMES = 1_048_576`, `MAX_SAMPLE_AMPLITUDE = 1.0e6`, FTZ `1e-30`, `-0.0 -> +0.0`, atomic rollback, shared `WorkBudget` charged upfront and at every loop level).
  - Round-1 audit fixes (#670): upfront `WorkBudget` charging in `RestorationChain::process_block_with_budget` and all inner loops (`DeClipper`, `DeClicker`, `SpectralDenoiser`), linear-detrended median/MAD in `DeClicker` preserving clean sinusoids, `ZeroDivision`/`ZeroDimension`/`InvalidParameter` taxonomy alignment on `q`/`ratio`/`window_size`, and LR4 doc alignment.
  - Round-2 boundary fix (#674): `DeClicker` clamps edge windows to full `eff_w = min(window_size, n) >= 5` (`n < 5` guard), preventing 3-point `mad == 0.0` collapse on `samples[n - 1]` at `window_size = 5`.
  - Warrant specification (`code/specs/audio-restoration.warrant`, byte-identical mirror), `tests/test_hostile_inputs.rs` (all 4 CWE families + `--release` `1_048_576`-frame `O(N)` throughput check), and `tests/test_pbt.rs` (SplitMix64 PBT).
