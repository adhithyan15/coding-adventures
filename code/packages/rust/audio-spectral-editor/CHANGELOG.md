# Changelog

All notable changes to the `audio-spectral-editor` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-23

### Added
- Initial pure, `#![forbid(unsafe_code)]`, zero-capability (`capabilities: []`) implementation of `AUD04`:
  - **2D Spectral Selection & Spot-Healing Brush (`src/spectral_edit.rs`)**:
    - `SpectralRegion`, `SpectralMask` (`MAX_MASKS = 256`, `[start_frame, end_frame)` x `[low_hz, high_hz]`, `feather_bins <= 64`, `feather_frames <= 32`, `gain_db in [-96.0, +24.0]`).
    - `SpectralSpotHeal` (`neighborhood_radius in 1..=16` bins/frames, iterative boundary-distance STFT magnitude inpainting with phase preservation / neighbor phasor reconstruction).
    - Bounded chunked `dsp-stft` forward analysis + `dsp-fft` synthesis with `COLA_NORM_FLOOR = 1.0e-3` safe overlap-add normalization.
  - **Audio Finders & Truncate Silence (`src/finders.rs`)**:
    - `find_silence` / `find_sound` (`threshold_db`, `min_duration_ms`).
    - `find_clipping` (`threshold in [0.1, 1.0]`, `min_run >= 1`).
    - `phase_correlation` (stereo `L`/`R` Pearson correlation in `[-1.0, +1.0]` with `1e-30` zero-energy guard).
    - `find_onsets` (spectral-flux / `music-analysis` onset regions).
    - `truncate_silence` (compresses or truncates long silent regions preserving `<= MAX_OUTPUT_FRAMES`, with optional raised-cosine splice crossfade).
  - **ITU-R BS.1770-4 Loudness Metering & Normalization (`src/loudness.rs`)**:
    - Self-contained K-weighting pre-filter + RLB high-pass (`|p| < 1.0` Jury-checked, zero `dsp-filters/` dependency) with exact `48_000` Hz coefficients and bilinear-transformed coefficients across `[8_000, 384_000]` Hz.
    - Channel weights (`1.0` for `L/R/C`, `1.41` for surround channels when `>= 4` ch, plus `Itu51WithLfe` and custom weights).
    - `Momentary` (`400 ms`), `ShortTerm` (`3000 ms`), `Integrated` LUFS (`-70 LKFS` absolute gate + `-10 LU` relative gate), `LRA` (EBU Tech 3342), 4x oversampled polyphase True-Peak, and `normalize_lufs(..., target_lufs, true_peak_ceiling_dbtp)`.
  - **Zero-CVE Hardening (`src/error.rs`, `src/lib.rs`)**:
    - Upfront caps (`MAX_CHANNELS = 16`, `MAX_INPUT_FRAMES = 1_048_576`, `MAX_OUTPUT_FRAMES = 4_194_304`, `MAX_MASKS = 256`, `MAX_SAMPLE_AMPLITUDE = 1.0e6`, `MAX_WORK_BUDGET = 268_435_456` charged upfront and on every inner loop), FTZ `1e-30` + `-0.0 -> +0.0`, zero recursion, checked arithmetic, `ZeroDivision`, and atomic rollback.
  - Round-1 audit fixes (`#682`/`#683`): `KWeightingFilter::process_sample` bounds/amplitude/atomicity enforcement, single-allocation local-patch `SpectralSpotHeal` + `O(1)` `map_region_to_grid` + `WorkBudget`-charged sort/grid, `OnsetConfig` `min_hop = max(fft_size / 8, 1)` + FFT-work budget + chunked `dsp-stft` fallback, and deduplicated `WorkBudget` validation across `measure_loudness` / `normalize_lufs_inplace` (`16ch x 1M` succeeds).
  - Warrant specification (`code/specs/audio-spectral-editor.warrant`, byte-identical mirror), `tests/test_hostile_inputs.rs`, and `tests/test_pbt.rs`.
