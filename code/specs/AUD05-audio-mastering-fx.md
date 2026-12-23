# AUD05 — Audio Mastering FX Suite (`audio-mastering-fx`)

**Status**: V1 specification (`audio-mastering-fx` Rust crate).

**Scope**: Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, zero-ambient-capability (`"capabilities": []`) studio mastering DSP suite built over `dsp-fft`, `daw-mixer`, and `daw-eq-dynamics` (with zero edits to `dsp-filters/` or `audio-mixer-realtime/`):

1. **Zero-CVE Hardening & Work Budget (`src/error.rs`, `src/lib.rs`)**:
   - Hard structural caps (**CWE-400**):
     - `MIN_CHANNELS = 1`, `MAX_CHANNELS = 16`
     - `MIN_SAMPLE_RATE_HZ = 8_000.0`, `MAX_SAMPLE_RATE_HZ = 384_000.0`
     - `MAX_INPUT_FRAMES = 1_048_576` (`2^20`)
     - `MAX_SAMPLE_AMPLITUDE = 1.0e6`
     - `MAX_WORK_BUDGET = 268_435_456` (`2^28`)
     - `SUBNORMAL_THRESHOLD = 1.0e-30`
   - **Upfront & Inner-Loop Work Accounting (`WorkBudget`)**: Every processing and FFT-initialization entrypoint validates `O(C)` shape & `frames <= MAX_INPUT_FRAMES`, then checks exact upfront + inner-loop work against `WorkBudget` **before** scanning samples or cloning buffers, charging `channels * frames` upfront AND every inner sample/band/partition/FFT pass against `MAX_WORK_BUDGET` (`ConvolutionReverb` charges `fft_work + num_partitions * bins` per pass and `init_sample_scan + ir_channels * num_partitions * init_fft_per_part` during `new` / `new_with_budget`; `MatchEq` provides `measure_profile_with_budget`, `fit_audio_with_budget`, and `process_block_with_budget`).
   - **Numeric Hygiene (`CWE-20`, `CWE-369`, `CWE-190`)**:
     - Every floating-point parameter, input sample, and output sample validates `.is_finite()` and `|sample| <= MAX_SAMPLE_AMPLITUDE` (output exceeding `1.0e6` fails closed with `OutOfRange { field: "output_sample" }` and atomic rollback for composable mastering chains).
     - Subnormal magnitudes (`|x| < SUBNORMAL_THRESHOLD`) and `-0.0` flush to canonical `+0.0` (FTZ), including inside `validate_positive_nonzero` before zero-divisor checks.
     - Zero divisors (`sample_rate_hz == 0.0`, `attack_ms == 0.0`, `release_ms == 0.0`, `ratio == 0.0`, `q == 0.0`) fail with explicit `MasteringError::ZeroDivision`.
     - Checked `u64`/`usize` arithmetic everywhere; zero recursion (**CWE-674**).
     - **Atomic Rollback**: Any `Err` on configuration or block processing leaves processor state, `WorkBudget`, and caller audio slices completely unchanged; `process_audio_block` validates both channel count and `sample_rate_hz` match.

2. **4-Band Linkwitz-Riley (LR4) Multiband Compressor / Limiter (`src/multiband.rs`)**:
   - Self-contained Jury/pole-checked (`|p| < 1.0`) 4th-order Linkwitz-Riley (`LP_2^2`, `HP_2^2`) 3-crossover network (`crossover_hz: [f64; 3]`), strictly ascending in `[20.0, 0.45 * sample_rate_hz]`.
   - Tree topology split at $f_2$ then $(f_1, f_3)$ with matched 2nd-order all-pass phase compensators ($A_3$ on the low/mid1 branch, $A_1$ on the mid2/high branch) so the bypassed crossover sum satisfies:
     $$H_{\text{low}}(z) + H_{\text{mid1}}(z) + H_{\text{mid2}}(z) + H_{\text{high}}(z) = A_1(z) A_2(z) A_3(z)$$
     guaranteeing a flat all-pass magnitude response $|H_{\text{sum}}(e^{j\omega})| \approx 1.0$ across `[0, Nyquist]`.
   - Independent per-band compressor (`threshold_db in [-120.0, 24.0]`, `ratio in [1.0, 20.0]`, `attack_ms in (0.0, 5000.0]`, `release_ms in (0.0, 10000.0]`, `makeup_db in [-36.0, 36.0]`, `knee_db in [0.0, 48.0]`, `solo: bool`, `bypass: bool`).
   - Master 4x polyphase true-peak safety limiter backed by `daw_eq_dynamics::LookaheadLimiter` (chunked safely in `<= 65_536`-frame slices), enforcing `|out| <= ceiling_linear` (default `0.0 dBFS` = `1.0`).

3. **31-Band ISO Graphic EQ + Match EQ (`src/graphic_eq.rs`)**:
   - Standard 31-band 1/3-octave ISO centers (`20.0 Hz` to `20_000.0 Hz`), safely skipping bands where `center_hz > 0.45 * sample_rate_hz`.
   - Bounded gain `[-18.0, +18.0] dB` per band (`MIN_GRAPHIC_GAIN_DB = -18.0`, `MAX_GRAPHIC_GAIN_DB = 18.0`), positive `Q` (`q == 0.0 -> ZeroDivision`, default 1/3-octave `4.3185`), self-contained Jury/pole-checked (`|p| < 1.0`) DFII-T peaking biquads.
   - `MatchEq`: measures 31-band spectral energy profiles (via symmetric `avail`-length Hann-windowed `dsp_fft::rfft_scalar` with Parseval window-energy normalization `(fft_size * sum(w_i^2))`), computes smoothed 31-band spectral difference (`reference - source`) with triangular band smoothing and `amount in [0.0, 1.0]`, clamps fitted curve strictly into `[-18.0, +18.0] dB`, and applies it via `GraphicEq`.

4. **Mid-Side Stereo Imager & Sidechain Auto-Duck (`src/stereo_duck.rs`)**:
   - `MidSideImager`: stereo (`channels == 2`) encoder/decoder with exact `M = (L + R) * 0.5`, `S = (L - R) * 0.5`, bounded `width in [0.0, 2.0]`, optional LR4 mono-bass crossover below `mono_below_hz` in `[20.0, 0.45 * sample_rate_hz]` (with matching all-pass compensation on `M`), and bit-clean inverse reconstruction when `width == 1.0` and `mono_below_hz == None`.
   - `AutoDuck`: sidechain envelope follower (`threshold_db in [-120.0, 24.0]`, `duck_db in [0.0, 48.0]`, `attack_ms in (0.0, 5000.0]`, `release_ms in (0.0, 10000.0]`, `hold_ms in [0.0, 10000.0]`) ducking the multi-channel target bed smoothly from a 1..=16-channel control signal.

5. **Uniformly Partitioned FFT Overlap-Save Convolution Reverb (`src/convolver.rs`)**:
   - `MAX_IR_SAMPLES = 960_000`, `MAX_PARTITIONS = 512`, `block_size` power-of-two in `[64, 4096]`.
   - `O(N log N)` frequency-domain partitioned convolution via `dsp_fft::{rfft_scalar, irfft_scalar}` (`N_fft = 2 * block_size`), zero naive `O(N^2)` inner loops.
   - `wet_dry in [0.0, 1.0]`, `ir_gain_norm: bool` (L2 energy normalization when enabled), zero-latency causal tail handling for arbitrary block sizes, matching direct time-domain linear convolution within `< 1e-4` on short IRs.

6. **Warrant Contract (`code/specs/audio-mastering-fx.warrant`)**:
   - Formalizes bounded channels, input frame caps, upfront work budget accounting, convolver partition bounds, strictly ascending crossover frequencies, graphic EQ gain bounds, multiband ratio bounds, auto-duck depth bounds, mid-side width bounds, and wet/dry bounds in Warrant v1.

## CWE Hardening Summary

| Constant | Value | Purpose / CWE |
|---|---|---|
| `MAX_CHANNELS` | `16` | Maximum audio channels (**CWE-400**) |
| `MAX_INPUT_FRAMES` | `1_048_576` | Maximum frames per `process_block` call (**CWE-400**) |
| `MAX_SAMPLE_AMPLITUDE` | `1.0e6` | Maximum absolute input/IR sample amplitude (**CWE-20**) |
| `MAX_WORK_BUDGET` | `268_435_456` | Upfront & inner-loop CPU work budget (**CWE-400**) |
| `MAX_IR_SAMPLES` | `960_000` | Maximum convolution impulse response length (**CWE-400**) |
| `MAX_PARTITIONS` | `512` | Maximum uniform FFT partitions (**CWE-400**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ threshold for subnormals and `-0.0` (**CWE-20**) |
