# `audio-spectral-editor` (`AUD04`)

Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, zero-capability (`capabilities: []`) Adobe Audition-style 2D spectral editor, audio finder suite, silence truncator, and ITU-R BS.1770-4 loudness meter & true-peak-bounded normalizer.

## Stack Position

`audio-spectral-editor` builds solely on workspace DSP and music-analysis crates (`dsp-fft`, `dsp-stft`, `music-analysis`) with zero external crates.io dependencies and zero dependency on `dsp-filters/` or legacy `audio-mixer-realtime/`.

## Capabilities

1. **2D Spectral Frequency Selection & Spot-Healing Brush (`spectral_edit`)**:
   - `SpectralRegion` & `SpectralMask` (`MAX_MASKS = 256`, time `[start_frame, end_frame)` x frequency `[low_hz, high_hz]`, raised-cosine feathering up to `64` bins and `32` frames, `gain_db in [-96.0, +24.0]`).
   - `SpectralSpotHeal` (`neighborhood_radius in 1..=16`): iterative boundary-distance STFT magnitude inpainting from clean surrounding time-frequency cells to remove coughs, squeaks, and narrowband clicks while preserving or smoothly interpolating phase.
   - Safe `COLA_NORM_FLOOR = 1.0e-3` overlap-add synthesis prevents `f32` IFFT roundoff amplification on silent boundaries.
2. **Audio Finders & Silence Truncation (`finders`)**:
   - `find_silence` / `find_sound` (`threshold_db`, `min_duration_ms`).
   - `find_clipping` (`threshold in [0.1, 1.0]`, `min_run >= 1`).
   - `phase_correlation` (stereo `L`/`R` Pearson correlation in `[-1.0, +1.0]` with `1e-30` zero-energy guard).
   - `find_onsets` (spectral-flux / `music-analysis` onset regions).
   - `truncate_silence` (compresses or truncates long silent regions preserving `<= MAX_OUTPUT_FRAMES`, with optional raised-cosine splice crossfade).
3. **ITU-R BS.1770-4 Loudness Metering & Normalization (`loudness`)**:
   - Self-contained K-weighting Stage 1 high-shelf + Stage 2 RLB high-pass (`|p| < 1.0` Jury-checked) supporting exact `48_000` Hz Table 1 coefficients and bilinear-transformed coefficients across `[8_000, 384_000]` Hz.
   - BS.1770-4 channel weights (`1.0` for `L/R/C`, `1.41` for surround channels when `channels >= 4`, plus optional `Itu51WithLfe` / custom weights).
   - `Momentary` (`400 ms`), `ShortTerm` (`3000 ms`), `Integrated` LUFS (`-70 LKFS` absolute gate + `-10 LU` relative gate), `LRA` (EBU Tech 3342), 4x polyphase True-Peak, and `normalize_lufs(..., target_lufs, true_peak_ceiling_dbtp)`.

## Quick Example

```rust
use audio_spectral_editor::{
    apply_spectral_masks, find_silence_mono, measure_loudness, normalize_lufs,
    LoudnessConfig, SpectralConfig, SpectralMask, SpectralRegion,
};

let sr = 48_000.0;
let mut audio = vec![0.0_f64; 48_000];
for (i, s) in audio.iter_mut().enumerate() {
    *s = 0.25 * (2.0 * std::f64::consts::PI * 1000.0 * (i as f64) / sr).sin();
}

// 1. Attenuate a 2D spectral region by -12 dB
let mask = SpectralMask::new(
    SpectralRegion::new(4_096, 16_384, 800.0, 1_200.0, 4, 2, sr).unwrap(),
    -12.0,
).unwrap();
let edited = apply_spectral_masks(&audio, SpectralConfig::default(), &[mask]).unwrap();
assert_eq!(edited.len(), audio.len());

// 2. Measure LUFS and normalize with a -1.0 dBTP true-peak ceiling
let report = measure_loudness(&[audio.as_slice()], LoudnessConfig::default()).unwrap();
assert!(report.integrated_lufs.is_some());
let normalized = normalize_lufs(&[audio.as_slice()], LoudnessConfig::default(), -14.0, -1.0).unwrap();
assert_eq!(normalized[0].len(), audio.len());

// 3. Detect silence
let silent = vec![0.0_f64; 4_800];
let regions = find_silence_mono(&silent, sr, -40.0, 50.0).unwrap();
assert_eq!(regions.len(), 1);
```

## Verification

```sh
cargo clippy --locked -p audio-spectral-editor --all-targets -- -D warnings
cargo test --locked -p audio-spectral-editor
cargo test --locked -p audio-spectral-editor --release
```
