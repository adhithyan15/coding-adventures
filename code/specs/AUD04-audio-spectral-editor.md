# AUD04 — Audio Spectral Editor (`audio-spectral-editor`)

**Status**: V1 specification (`audio-spectral-editor` Rust crate).

**Scope**: Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, zero-capability (`capabilities: []`) Adobe Audition-style 2D spectral editing, audio region finders, silence truncation, and ITU-R BS.1770-4 loudness metering & true-peak-bounded normalization:

1. **Zero-CVE Bounded Domain, Numeric Hygiene & Shared `WorkBudget` (`src/error.rs`)**:
   - Upfront security caps against resource exhaustion (**CWE-400 / CWE-407**):
     - `MIN_CHANNELS = 1`, `MAX_CHANNELS = 16`
     - `MIN_SAMPLE_RATE_HZ = 8_000.0`, `MAX_SAMPLE_RATE_HZ = 384_000.0`
     - `MAX_INPUT_FRAMES = 1_048_576` (`2^20`)
     - `MAX_OUTPUT_FRAMES = 4_194_304` (`2^22`)
     - `MAX_MASKS = 256`
     - `MAX_FEATHER_BINS = 64`
     - `MAX_FEATHER_FRAMES = 32`
     - `MAX_SPOT_RADIUS = 16`
     - `MIN_GAIN_DB = -96.0`, `MAX_GAIN_DB = 24.0`
     - `MIN_CLIP_THRESHOLD = 0.1`, `MAX_CLIP_THRESHOLD = 1.0`
     - `MIN_FFT_SIZE = 64`, `MAX_FFT_SIZE = 8_192`
     - `COLA_NORM_FLOOR = 1.0e-3`
     - `MAX_SAMPLE_AMPLITUDE = 1.0e6`
     - `SUBNORMAL_THRESHOLD = 1.0e-30` (Flush-to-Zero canonicalization, `-0.0 -> +0.0`)
     - `MAX_WORK_BUDGET = 268_435_456` (`2^28` work units per call, charged **upfront** on `channels * frames` and on every inner loop, mask, bin, frame, and filter sample)
   - Every floating-point input validates `.is_finite()`, rejects `NaN` / `±Inf`, enforces `|x| <= MAX_SAMPLE_AMPLITUDE` on audio samples, rejects zero divisors with `ZeroDivision`, and flushes `-0.0` and subnormals (`|x| < SUBNORMAL_THRESHOLD`) to `+0.0`.
   - Checked `u64` / `usize` arithmetic before every allocation (**CWE-190 / CWE-191 / CWE-789**).
   - Zero recursion (**CWE-674**).
   - Atomic rollback: any failed call leaves caller buffers byte-for-byte unchanged.

2. **2D Spectral Frequency Selection & Spot-Healing Brush (`src/spectral_edit.rs`)**:
   - **STFT Analysis / Synthesis**: Uses bounded chunked `dsp_stft::stft` (with `dsp_stft::WindowType`) and `dsp_fft::irfft_scalar`, with symmetric edge padding (`pad = fft_size - hop_size`) and `COLA_NORM_FLOOR = 1.0e-3` safe overlap-add normalization so `f32` IFFT roundoff noise on silent edges is never amplified.
   - **`SpectralRegion`**: 2D time-frequency rectangle `[start_frame, end_frame)` (sample frames, `start_frame < end_frame <= total_frames`) x `[low_hz, high_hz]` (`0.0 <= low_hz <= high_hz <= sample_rate_hz * 0.5`) with raised-cosine edge feathering (`feather_bins <= 64`, `feather_frames <= 32`).
   - **`SpectralMask` (`MAX_MASKS = 256`)**: Applies localized dB gain (`gain_db in [-96.0, +24.0]`) weighted by the 2D raised-cosine feather envelope `alpha(m, k) = w_t(m) * w_f(k)`. Overlapping masks accumulate dB deltas clamped to `[MIN_GAIN_DB, MAX_GAIN_DB]`. A `0.0 dB` mask acts as a unity STFT/ISTFT roundtrip.
   - **`SpectralSpotHeal`**: STFT-based 2D time-frequency neighborhood magnitude inpainting (`neighborhood_radius in 1..=16` bins/frames, `strength in [0.0, 1.0]`, plus `feather_bins <= 64` / `feather_frames <= 32`). Uses iterative boundary-distance ("onion-peel") inverse-distance-weighted inpainting from clean surrounding spectrogram cells outside the core mask so coughs, squeaks, and narrowband clicks are smoothly healed while preserving or smoothly interpolating phase without zero-division.

3. **Audio Finders & Truncate Silence (`src/finders.rs`)**:
   - **`find_silence` / `find_sound`**: Multi-channel and mono region finders parametrized by `threshold_db in [-120.0, 24.0]` and `min_duration_ms in [0.0, 600_000.0]`. `find_sound` bridges short sub-threshold zero-crossing dips (`<= min(10 ms, min_frames)`) so continuous tones do not fragment on cycle zero crossings while preserving true silent gaps.
   - **`find_clipping`**: Detects contiguous same-sign clipped runs where `|x[i]| >= threshold` (`threshold in [0.1, 1.0]`, `min_run >= 1`), returning channel, frame bounds, polarity, and peak amplitude.
   - **`phase_correlation`**: Stereo `L`/`R` centered Pearson correlation strictly bounded to `[-1.0, +1.0]` with `SUBNORMAL_THRESHOLD = 1.0e-30` zero-energy guard (returning `+0.0` for silent, subnormal, or zero-variance inputs).
   - **`find_onsets`**: Combines `music-analysis` (`coding_adventures_music_analysis::detect_onsets_samples` when `sample_rate_hz <= 192_000.0` and single-chunk STFT fits within `dsp_stft::MAX_SAMPLES`, and chunked `compute_spectral_flux_step` via `dsp_stft::stft` up to `384_000.0` Hz or large frame counts), enforcing `hop_size in [max(fft_size / 8, 1), fft_size]` and charging `est_frames * fft_size * log2(fft_size)` upfront to `WorkBudget`.
   - **`truncate_silence`**: Compresses or truncates long silent regions (`>= min_silence_ms`) down to `max_retained_silence_ms` (or by `compression_ratio >= 1.0`), enforcing `output_frames <= MAX_OUTPUT_FRAMES` with optional raised-cosine splice crossfade (`crossfade_ms in [0.0, 5_000.0]`).

4. **ITU-R BS.1770-4 Loudness Metering & Normalization (`src/loudness.rs`)**:
   - **Self-Contained K-Weighting**: Stage 1 high-shelf pre-filter + Stage 2 RLB high-pass filter using exact ITU-R BS.1770-4 Table 1 coefficients at `48_000` Hz and bilinear-transformed coefficients across `[8_000, 384_000]` Hz, every stage verified via Jury stability triangle + exact pole radius check (`|p| < 1.0`), with zero `dsp-filters/` dependency.
   - **Channel Weights**: `1.0` for `L/R/C` (`1..=3` ch), `1.41` (`+1.5 dB`) for surround channels when `channels >= 4` (`[1.0, 1.0, 1.41, 1.41]` for 4-ch, `[1.0, 1.0, 1.0, 1.41, ...]` for `>= 5`-ch, plus optional `Itu51WithLfe` with `0.0` on ch 3 LFE or `Custom`).
   - **Gated Loudness & LRA**:
     - `Momentary` (`400 ms` sliding blocks, `100 ms` hop)
     - `ShortTerm` (`3000 ms` sliding blocks, `100 ms` hop)
     - `Integrated` LUFS (`-70.0 LKFS` absolute gate followed by `-10.0 LU` relative gate per BS.1770-4)
     - `LRA` (EBU Tech 3342 Loudness Range across `-20.0 LU`-gated `ShortTerm` blocks: `P95 - P10`)
   - **4x True-Peak & `normalize_lufs`**: 4-phase 48-tap (12 taps/phase) Kaiser-windowed sinc polyphase FIR interpolator (`sum(taps) == 1.0` per phase). `normalize_lufs(..., target_lufs, true_peak_ceiling_dbtp)` scales by `min(desired_gain, ceiling_lin / true_peak_lin)` so both loudness target and true-peak ceiling are respected atomically without clipping.

5. **Exact-Domain Warrant Contract (`code/specs/audio-spectral-editor.warrant`)**:
   Formalizes the bounded integer validation domains, region ordering, zero-division/zero-dimension guards, `WorkBudget` charging monotonicity, and FTZ zero-preservation invariants in Warrant v0.

## Relationship to Existing Specs

`AUD04` sits alongside `AUD01` (`audio-edit-core`), `AUD02` (`audio-time-pitch`), and `AUD03` (`audio-restoration`), depending only on `dsp-fft`, `dsp-stft`, and `music-analysis`, and never touching `dsp-filters/` or legacy `audio-mixer-realtime/`.

## CWE Hardening Summary

| Constant / Guard | Value / Rule | Purpose / CWE |
|---|---|---|
| `MAX_CHANNELS` | `16` | Maximum audio channels (**CWE-400**) |
| `MAX_INPUT_FRAMES` | `1_048_576` | Maximum input frames per call (**CWE-400**) |
| `MAX_OUTPUT_FRAMES` | `4_194_304` | Maximum output frames per call (**CWE-400**) |
| `MAX_MASKS` | `256` | Maximum 2D spectral masks per call (**CWE-400**) |
| `MAX_FEATHER_BINS` / `MAX_FEATHER_FRAMES` | `64` / `32` | Maximum 2D mask feather radii (**CWE-400**) |
| `MAX_SPOT_RADIUS` | `16` | Maximum spot-healing neighborhood radius (**CWE-400**) |
| `MAX_FFT_SIZE` | `8_192` | Maximum STFT window size (**CWE-400**) |
| `MAX_WORK_BUDGET` | `268_435_456` | Shared per-call loop work budget (**CWE-400 / CWE-407**) |
| `COLA_NORM_FLOOR` | `1.0e-3` | Safe OLA normalization floor (**CWE-369 / Numeric**) |
| `MAX_SAMPLE_AMPLITUDE` | `1.0e6` | Input amplitude cap preventing overflow (**CWE-20**) |
| `SUBNORMAL_THRESHOLD` | `1.0e-30` | FTZ canonicalization (`-0.0 -> +0.0`) & correlation guard (**CWE-20 / CWE-369**) |
| Jury + pole radius check | `\|p\| < 1.0` | Guarantees K-weighting biquad BIBO stability (**CWE-20**) |
