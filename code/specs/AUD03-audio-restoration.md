# AUD03 — Audio Restoration Suite (`audio-restoration`)

**Status**: V1 specification (`audio-restoration` Rust crate).

**Scope**: Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, zero-capability (`capabilities: []`) Audacity / Adobe Audition-style audio restoration suite implementing six complementary restoration stages and a unified composable `RestorationChain`:

1. **Bounded Domain, Numeric Hygiene & Shared `WorkBudget` (`src/error.rs`)**:
   - Upfront security caps against resource exhaustion (**CWE-400 / CWE-407**):
     - `MIN_CHANNELS = 1`, `MAX_CHANNELS = 16`
     - `MIN_SAMPLE_RATE_HZ = 8_000.0`, `MAX_SAMPLE_RATE_HZ = 384_000.0`
     - `MAX_INPUT_FRAMES = 1_048_576` (`2^20`)
     - `MAX_SAMPLE_AMPLITUDE = 1.0e6`
     - `SUBNORMAL_THRESHOLD = 1.0e-30` (Flush-to-Zero canonicalization, `-0.0 -> +0.0`)
     - `COLA_NORM_FLOOR = 1.0e-3` (safe OLA normalization floor preventing `f32` IFFT roundoff amplification on silent edges)
     - `MIN_FFT_SIZE = 64`, `MAX_FFT_SIZE = 8_192`
     - `MAX_REDUCTION_DB = 48.0`, `MAX_FREQ_SMOOTHING_BINS = 15`
     - `MAX_CLICK_RUN = 128`, `MAX_CLICK_WINDOW = 65`
     - `MAX_CLIP_RUN = 128`, `MIN_CLIP_THRESHOLD = 0.1`, `MAX_CLIP_THRESHOLD = 1.0`
     - `MAX_HUM_HARMONICS = 10`
     - `MIN_DEESS_FREQ_HZ = 2_000.0`, `MAX_DEESS_FREQ_HZ = 12_000.0`, `MIN_DEESS_RATIO = 1.0`, `MAX_DEESS_RATIO = 20.0`
     - `MIN_DC_POLE_R = 0.95`, `MAX_DC_POLE_R = 0.9999`
     - `MAX_CHAIN_STAGES = 16`
     - `MAX_WORK_BUDGET = 268_435_456` (`2^28` work units per call, charged at every loop level)
   - Every floating-point input validates `.is_finite()`, rejects `NaN` / `±Inf`, enforces `|x| <= MAX_SAMPLE_AMPLITUDE` on audio samples, and flushes `-0.0` and subnormals (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`.
   - Checked `u64` / `usize` arithmetic before every allocation (**CWE-190 / CWE-191 / CWE-789**).
   - Zero recursion (**CWE-674**); all ring/sliding buffers use `std::collections::VecDeque` (`O(1)` pop/push, zero `Vec::drain` `O(N^2)` memmove).
   - Atomic rollback: any failed `&mut self` call leaves processor state and caller buffers completely unmodified.

2. **Spectral Noise Reduction (`SpectralDenoiser`, `src/denoiser.rs`)**:
   - `capture_noise_profile(&mut self, noise_only: &[f64]) -> Result<(), RestorationError>`:
     - Computes bounded STFT frames via `dsp_stft::stft` (for `noise_only.len() >= fft_size`) or single-frame `dsp_fft::rfft_scalar` (for shorter clips, zero-padded to `fft_size`) with a periodic Hann analysis window (`dsp_stft::WindowType::Hann`).
     - Estimates the per-bin noise power floor by blending mean and strided-median magnitude-squared spectra (`<= 512` sampled frames for median) so isolated transients in the noise sample do not skew the profile.
   - `process(&mut self, input: &[f64]) -> Result<Vec<f64>, RestorationError>` and `process_inplace(&mut self, samples: &mut [f64]) -> Result<(), RestorationError>`:
     - Uses Ephraim-Malah decision-directed a priori SNR estimation (`xi_k = alpha * prev_gain^2 * prev_gamma + (1 - alpha) * max(gamma - 1, 0)`) and Wiener spectral gain (`xi_k / (1 + xi_k)`), clamped to `[10^(-reduction_db / 20), 1.0]` with `reduction_db in [0.0, 48.0]`, configurable `sensitivity in [0.1, 20.0]`, `time_smoothing in [0.0, 0.99]`, and triangular frequency-bin smoothing across `[-freq_smoothing_bins, +freq_smoothing_bins]` (`freq_smoothing_bins <= 15`) to suppress musical noise.
     - Overlap-add synthesis (`hop = fft_size / 4` default, padded at edges by `fft_size - hop` or guarded by `ola_norm > COLA_NORM_FLOOR = 1.0e-3`) guarantees `f32` IFFT roundoff noise is never amplified on silent edges and `reduction_db = 0.0` acts as unity bypass.

3. **De-Click / De-Pop (`DeClicker`, `src/declicker.rs`)**:
   - `O(N)` `VecDeque`-backed sliding window of odd width `window_size in [5, 65]` (default `15`) tracking first-difference slope (`med_slope`) via binary insertion/removal (zero `Vec::drain` memmove) and detrending the local window `d[j] = x[j] - med_slope * (j - n)` on stack buffers (`<= MAX_CLICK_WINDOW`).
   - Computes local median `med[n]` and local median absolute deviation `mad[n] = median(|d - med[n]|)` on the same detrended window.
   - Flags impulsive samples where `|x[n] - med[n]| > threshold_sigma * (1.4826 * mad[n] + mad_floor)` (where `threshold_sigma in [2.0, 30.0]`).
   - Groups contiguous flagged impulses into runs `[start..end]`; runs with `1 <= len <= max_click_len` (`<= MAX_CLICK_RUN = 128`) are repaired via overshoot-clamped cubic Hermite interpolation (when 2 clean anchors exist on both sides) or linear interpolation (at single-anchor boundaries). Runs longer than `max_click_len` are preserved intact so sustained transients are not smeared.

4. **De-Clip (`DeClipper`, `src/declipper.rs`)**:
   - Detects contiguous same-sign clipped runs where `x[i].abs() >= threshold` (`threshold in [0.1, 1.0]`).
   - For bounded clipped runs (`1 <= len <= max_clip_run <= MAX_CLIP_RUN = 128`) bounded by unclipped left and right anchors, reconstructs the clipped dome via cubic Hermite interpolation constrained by local boundary slopes (`m0`, `m1`) and bounded amplitude envelope (`<= MAX_SAMPLE_AMPLITUDE`, optional `gain_headroom_db in [-24.0, 0.0]`).
   - All-clipped or flat-zero inputs (which lack unclipped anchors or exceed `MAX_CLIP_RUN`) pass through safely with guaranteed finite, FTZ-canonicalized outputs.

5. **Harmonic De-Hummer (`DeHummer`, `src/dehummer.rs`)**:
   - Self-contained pole-checked 2nd-order DFII-T RBJ biquad notch cascade (zero `dsp-filters/` dependency).
   - Supports `HumFrequency::Hz50` (`50.0 Hz`) or `HumFrequency::Hz60` (`60.0 Hz`) fundamental with `harmonics in 1..=10` (`MAX_HUM_HARMONICS = 10`) and `q in [1.0, 100.0]`.
   - Every active harmonic `h * f0 < 0.495 * sample_rate_hz` undergoes Jury stability triangle verification (`|a2| < 1`, `1 + a1 + a2 > 0`, `1 - a1 + a2 > 0`) and exact pole radius verification (`max(|p1|, |p2|) < 1.0`).

6. **Split-Band De-Esser (`DeEsser`, `src/deesser.rs`)**:
   - Self-contained pole-checked 4th-order Linkwitz-Riley (`LR4 = LP_2^2, HP_2^2`) crossover (`low_band + gain * high_band` yields exact 0.0 dB allpass magnitude when `gain == 1.0`) paired with a 2nd-order RBJ bandpass sibilance detector at `sibilance_freq_hz in [2000.0, 12000.0]` Hz (also guarded by `< 0.495 * sample_rate_hz`).
   - Smooth `f64` exponential moving average (EMA) RMS squared-envelope detector (`rms_sq` with bounded `attack_ms in [0.1, 100.0]` and `release_ms in [5.0, 500.0]`) applies gain reduction (`ratio in [1.0, 20.0]`, `threshold_db in [-60.0, 0.0]`, `max_reduction_db in [0.0, 24.0]`) solely to the high band (`out = low_band + gain * high_band`).

7. **DC Offset Removal (`DcRemover`, `src/dc_remover.rs`)**:
   - Self-contained passive 1-pole DC-blocking high-pass filter (`H(z) = 0.5 * (1 + R) * (1 - z^-1) / (1 - R * z^-1)`) with `R in [0.95, 0.9999]`, `1 - R in [1e-4, 0.05]`, zero at `z = 1` (exact DC rejection), pole strictly inside the unit circle (`|p| = R < 1.0`), and passive Nyquist gain (`<= 1.0`), with zero `dsp-filters/` dependency.
   - Offline Neumaier-compensated mean subtraction helpers `remove_dc_mean` and `remove_dc_mean_inplace`.

8. **Unified `RestorationChain` (`src/lib.rs`)**:
   - Composable multi-channel (`1..=16` channels) processing chain supporting up to `MAX_CHAIN_STAGES = 16` stages across all 6 restoration algorithms.
   - Threads one shared `WorkBudget` across every stage and inner loop, validates all inputs and allocates staged buffers upfront, and commits state and outputs atomically on `Ok`.

## CWE Hardening Summary

| Constant / Guard | Value / Rule | Purpose / CWE |
|---|---|---|
| `MAX_CHANNELS` | `16` | Maximum audio channels (**CWE-400**) |
| `MAX_INPUT_FRAMES` | `1_048_576` | Maximum frames per call (**CWE-400**) |
| `MAX_FFT_SIZE` | `8_192` | Maximum STFT window size (**CWE-400**) |
| `MAX_CLICK_RUN` / `MAX_CLIP_RUN` | `128` | Maximum interpolated impulse/clip run (**CWE-400**) |
| `MAX_HUM_HARMONICS` | `10` | Maximum notch cascade stages (**CWE-400**) |
| `MAX_CHAIN_STAGES` | `16` | Maximum stages in `RestorationChain` (**CWE-400**) |
| `MAX_WORK_BUDGET` | `268_435_456` | Shared per-call loop work budget (**CWE-400 / CWE-407**) |
| `COLA_NORM_FLOOR` | `1.0e-3` | Safe OLA normalization floor (**CWE-369 / Numeric**) |
| `MAX_SAMPLE_AMPLITUDE` | `1.0e6` | Input amplitude cap preventing overflow (**CWE-20**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ canonicalization (`-0.0 -> +0.0`) (**CWE-20**) |
| `VecDeque` ring windows | Zero `Vec::drain` | Prevents `O(N^2)` memmove (**CWE-407**) |
| Jury + pole radius check | `|p| < 1.0` | Guarantees IIR filter BIBO stability (**CWE-20**) |
