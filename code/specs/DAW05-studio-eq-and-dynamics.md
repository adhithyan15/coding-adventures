# DAW05 — Studio EQ, Dynamics & ITU-R BS.1770 Loudness Metering

**Status**: V1 specification (`daw-eq-dynamics` Rust crate).

**Scope**: Pure, deterministic, real-time-safe, `#![forbid(unsafe_code)]`,
zero-dependency studio equalization, dynamic range processing, brickwall
limiting, noise gating, and broadcast loudness / 4x true-peak metering:

1. **8-Band Parametric EQ (`ParametricEq`, `EqBand`, `EqBandType`, `EqTopology`)** —
   Up to `MAX_EQ_BANDS = 8` stereo/multichannel bands (`Hpf`, `Lpf`, `Bandpass`,
   `Notch`, `Peaking`, `LowShelf`, `HighShelf`) supporting both **ZDF
   State-Variable (TPT SVF)** and **DFII-T Biquad** topologies with explicit
   pole-radius stability verification (`|p| < 1`), Nyquist guard
   (`0 < freq_hz < 0.495 * sample_rate_hz`), `Q > 0`, bounded gain
   (`[-36.0, +36.0] dB`), and Flush-to-Zero (FTZ) denormal flushing (`1.0e-30`).
2. **VCA / RMS Compressor (`Compressor`, `CompressorConfig`, `DetectionMode`)** —
   Peak or exponential RMS detection (`DetectionMode::Peak | Rms`), threshold dB,
   ratio (`1.0..=100.0`), C1-continuous soft knee (`0.0..=48.0 dB`), attack and
   release times (ms), makeup gain dB, optional external sidechain slice, bounded
   lookahead (`0.0..=50.0 ms`), and stereo/multichannel linked detection.
3. **Brickwall Lookahead Limiter (`LookaheadLimiter`, `LookaheadLimiterConfig`)** —
   Bounded lookahead (`0.0..=50.0 ms`), ceiling dB (`[-60.0, 0.0] dBFS`),
   4x polyphase lookahead envelope with monotonic sliding-window minimum, and
   closed-form per-frame true-peak ceiling enforcement guaranteeing
   `post.true_peak <= ceiling_linear + 1e-9` with zero inter-sample overshoot escapes.
4. **Noise Gate / Expander (`NoiseGate`, `NoiseGateConfig`, `GateState`)** —
   Open threshold dB, downward expansion ratio (`1.0..=100.0`), hysteresis dB
   (`0.0..=24.0 dB`), attack, hold, and release times (ms), attenuation floor /
   range (`[-120.0, 0.0] dB`), optional external sidechain, and multichannel
   linked detection.
5. **ITU-R BS.1770 LUFS / RMS / 4x Polyphase True-Peak Meter (`LoudnessMeter`)** —
   Two-stage K-weighting pre-filter using exact 48 kHz ITU-R BS.1770-4
   coefficients and bilinear-warped coefficients for general sample rates
   (`8_000.0..=384_000.0 Hz`), 400 ms momentary LUFS, 3 s short-term LUFS,
   O(1)-memory absolute (`-70.0 LUFS`) and relative (`-10.0 LU`) gated
   integrated LUFS, RMS, and 4x polyphase True-Peak.

## 1. Relationship to Existing Specs & AF-04a Guardrail

`DAW05` is strictly self-contained. It **must not** depend on or modify
`code/packages/{rust,python,typescript}/dsp-filters/` (`AF-04a`), nor pull in
external crates (`Cargo.toml` has empty `[dependencies]` and `[dev-dependencies]`).

## 2. Hardening & Zero-CVE Guarantees

Every public entry point enforces fail-closed security boundaries:

| Constant | Value | Purpose |
|---|---|---|
| `MIN_SAMPLE_RATE_HZ` | `1.0` | Lower rate bound for EQ/dynamics (**CWE-369**) |
| `MIN_LOUDNESS_SAMPLE_RATE_HZ` | `8_000.0` | Lower rate bound for K-weighting bilinear prewarp (**CWE-20 / CWE-369**) |
| `MAX_SAMPLE_RATE_HZ` | `384_000.0` | Upper sample-rate bound (**CWE-400**) |
| `MAX_CHANNELS` | `16` | Maximum channels per processor (**CWE-400**) |
| `MAX_BLOCK_FRAMES` | `65_536` | Maximum frames per `process_block` call (**CWE-400**) |
| `MAX_EQ_BANDS` | `8` | Maximum bands in `ParametricEq` (**CWE-400**) |
| `NYQUIST_GUARD_RATIO` | `0.495` | Upper EQ cutoff ratio `freq_hz < 0.495 * sample_rate_hz` (**CWE-20**) |
| `MIN_Q` / `MAX_Q` | `1.0e-4` / `1_000.0` | Positive resonance bounds (`Q == 0.0` -> `ZeroDivision`) (**CWE-369**) |
| `MIN_EQ_GAIN_DB` / `MAX_EQ_GAIN_DB` | `-36.0` / `+36.0` | Bounded EQ shelf/peak gain (**CWE-20**) |
| `MIN_RATIO` / `MAX_RATIO` | `1.0` / `100.0` | Dynamics compression/expansion ratio (`0.0` -> `ZeroDivision`) (**CWE-369**) |
| `MIN_KNEE_DB` / `MAX_KNEE_DB` | `0.0` / `48.0` | Bounded soft-knee width (**CWE-20**) |
| `MAX_LOOKAHEAD_MS` | `50.0` | Bounded lookahead delay (`0.0..=50.0 ms`) (**CWE-400**) |
| `MIN_CEILING_DB` / `MAX_CEILING_DB` | `-60.0` / `0.0` | Limiter ceiling dBFS bounds (**CWE-20**) |
| `MIN_GATE_FLOOR_DB` / `MAX_GATE_FLOOR_DB` | `-120.0` / `0.0` | Noise gate attenuation floor bounds (**CWE-20**) |
| `MIN_HYSTERESIS_DB` / `MAX_HYSTERESIS_DB` | `0.0` / `24.0` | Noise gate hysteresis bounds (**CWE-20**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold flushing denormals and `-0.0` to `+0.0` (**CWE-20**) |

### CWE Coverage
- **CWE-20 (Improper Input Validation)**: Every scalar parameter and every sample
  in every audio/sidechain slice is validated with `.is_finite()` before state
  mutation. `NaN`, `±Inf`, out-of-range frequencies/gains/thresholds/ceilings,
  and Nyquist violations fail closed. Denormals (`|x| < 1.0e-30`) and `-0.0` are
  flushed to `+0.0`.
- **CWE-190 / CWE-369 (Integer Overflow / Division by Zero)**: Delay/lookahead
  and hop sizes use bounded `f64` checks and `checked_mul` / `checked_add`. Zero
  sample rate, zero `Q`, zero `ratio`, and zero channel counts return explicit
  `ZeroDivision` / `ZeroDimension` errors.
- **CWE-400 (Resource Exhaustion)**: Upfront bounds on channels (`16`), EQ bands
  (`8`), block frames (`65_536`), lookahead (`50 ms`), and O(1)-memory integrated
  LUFS histogram (`14_000` 0.01-LU bins) prevent unbounded heap growth.
- **CWE-674 (Unbounded Recursion)**: Zero recursion anywhere in the crate.
- **CWE-681 (Numeric Conversion Safety)**: No lossy narrowing casts; validated
  bounds precede integer index and sample-count conversions.
- **Atomicity on Error**: All `process_block`, `set_bands`, and `set_band` calls
  validate shapes, parameters, and all input/sidechain samples *before* mutating
  internal filter/envelope state or output slices.

## 3. Mathematical Specification

### 3.1 Parametric EQ Topologies & Pole Stability
- **DFII-T Biquad**: Standard RBJ Audio EQ Cookbook coefficients normalized by
  `a0`, updated via Direct Form II Transposed (`y = b0*x + s1`,
  `s1' = b1*x - a1*y + s2`, `s2' = b2*x - a2*y`).
- **ZDF State-Variable Filter (TPT SVF)**: Cytomic trapezoidal-integrated SVF
  (`g0 = tan(pi * f0 / fs)`, `a1 = 1 / (1 + g*(g + k))`, `a2 = g*a1`, `a3 = g*a2`)
  with exact discrete-time denominator `d0 = 1 + k*g + g^2`,
  `a1_eq = 2*(g^2 - 1)/d0`, `a2_eq = (1 - k*g + g^2)/d0`.
- **Pole Verification**: For every band (both ZDF SVF and DFII-T), the Jury
  stability conditions (`|a2| < 1`, `1 + a1 + a2 > 0`, `1 - a1 + a2 > 0`) and
  exact root magnitude `max(|p1|, |p2|) < 1.0` are verified at design time; any
  failure returns `EqDynamicsError::UnstableFilter`.

### 3.2 Brickwall Lookahead True-Peak Limiter
Using the ITU-R BS.1770 4x polyphase FIR taps (`0.00`, `0.25`, `0.50`, `0.75`):
1. Lookahead detector computes the 4x true-peak of incoming frames and tracks
   the sliding-window minimum required gain over `lookahead_frames` using a
   bounded monotonic `VecDeque`.
2. Gain envelope tracks downward at least as fast as the lookahead minimum
   (`gain_envelope <= target_gain`) and recovers exponentially via `release_ms`.
3. Per-frame closed-form safety clamping solves `|a + b * g| <= ceiling_linear`
   across all 3 fractional polyphase rows and all active boundary windows
   (`[h0, h1, h2, y]`, `[h1, h2, y, 0]`, `[h2, y, 0, 0]`, and block-start
   `[0, h2, y, 0]` / `[0, h1, h2, y]`), guaranteeing
   `post.true_peak <= ceiling_linear + 1e-9`.

### 3.3 ITU-R BS.1770-4 Loudness & 4x True-Peak
- At `48_000 Hz`, K-weighting uses the exact ITU-R BS.1770-4 Table 1/2 biquad
  coefficients. At general sample rates `[8_000, 384_000] Hz`, coefficients are
  bilinear-prewarped from the BS.1770 analog prototype (`f0_1 = 1681.97445 Hz`,
  `f0_2 = 38.13547 Hz`).
- 100 ms sub-blocks feed 400 ms momentary (4 sub-blocks), 3.0 s short-term
  (30 sub-blocks), and the 0.01-LU histogram for integrated two-stage gated LUFS
  (`Gamma_a = -70.0 LUFS`, `Gamma_r = L_abs - 10.0 LU`).
