# audio-restoration

Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`, zero-capability Rust crate implementing **AUD03**: an Audacity / Adobe Audition-style audio restoration suite.

## Algorithms

1. **Spectral Noise Reduction (`SpectralDenoiser`)**:
   - Captures a stationary noise floor via bounded STFT frames (`capture_noise_profile`) using `dsp-stft` and `dsp-fft` with a blended mean/strided-median magnitude-squared estimate.
   - Applies Ephraim-Malah decision-directed MMSE / Wiener spectral gain reduction (`reduction_db` in `[0.0, 48.0]`), `sensitivity`, `time_smoothing`, triangular frequency smoothing (`<= 15` bins) to suppress musical noise, and `COLA_NORM_FLOOR = 1.0e-3` so `f32` IFFT roundoff is never amplified on silent edges.
2. **De-Click / De-Pop (`DeClicker`)**:
   - `O(N)` `VecDeque`-backed sliding-window median and MAD (median absolute deviation) impulse detector with bounded overshoot-clamped cubic Hermite / linear interpolation over detected runs (`<= MAX_CLICK_RUN = 128`, zero `Vec::drain` `O(N^2)` memmove).
3. **De-Clip (`DeClipper`)**:
   - Same-sign peak clipping threshold detector (`threshold` in `[0.1, 1.0]`) and bounded cubic Hermite / slope-constrained peak reconstruction (`<= MAX_CLIP_RUN = 128`), guaranteeing finite outputs even on all-clipped or flat-zero signals.
4. **Harmonic De-Hummer (`DeHummer`)**:
   - Self-contained pole-checked 2nd-order DFII-T biquad notch cascade (`50.0 Hz` or `60.0 Hz` fundamental + `1..=10` harmonics below Nyquist, strictly `|p| < 1.0`, zero `dsp-filters/` dependency).
5. **Split-Band De-Esser (`DeEsser`)**:
   - Self-contained pole-checked 4th-order Linkwitz-Riley (`LR4 = LP_2^2, HP_2^2`) crossover (`low_band + gain * high_band`) + RBJ bandpass sibilance detector (`[2000.0, 12000.0]` Hz) + smooth `f64` EMA RMS envelope gain reduction (`ratio` in `[1.0, 20.0]`, bounded attack/release).
6. **DC Offset Removal (`DcRemover`)**:
   - Self-contained passive 1-pole DC-blocking high-pass filter (`R` in `[0.95, 0.9999]`, `1 - R` bounded, zero `dsp-filters/` dependency) plus Neumaier-compensated offline mean subtraction helpers (`remove_dc_mean`, `remove_dc_mean_inplace`).
7. **Unified `RestorationChain`**:
   - Composable multi-channel (`1..=16` channels) chain threading one shared `WorkBudget` across every stage and inner loop, with checked `u64`/`usize` arithmetic, `MAX_INPUT_FRAMES = 1_048_576`, `MAX_SAMPLE_AMPLITUDE = 1.0e6`, FTZ `1e-30` (`-0.0 -> +0.0`), zero recursion, and atomic rollback on error.

## Example

```rust
use audio_restoration::{
    DcRemoverConfig, DeClickerConfig, DeClipperConfig, DeEsserConfig, DeHummerConfig,
    HumFrequency, RestorationChain,
};

let mut chain = RestorationChain::new(48_000.0, 1).unwrap();
chain.add_dc_remover(DcRemoverConfig::default()).unwrap();
chain
    .add_de_hummer(DeHummerConfig {
        fundamental: HumFrequency::Hz60,
        harmonics: 5,
        q: 30.0,
    })
    .unwrap();
chain.add_de_clicker(DeClickerConfig::default()).unwrap();
chain.add_de_clipper(DeClipperConfig::default()).unwrap();
chain.add_de_esser(DeEsserConfig::default()).unwrap();

let mut mono = vec![0.25_f64; 2_048];
chain.process_block(&mut [&mut mono]).unwrap();
```

## Security & Verification

- `#![forbid(unsafe_code)]`, `required_capabilities.json` declares `[]` (`ca-capability-analyzer-rs` clean).
- Formal boundary contract in `code/specs/audio-restoration.warrant` (mirrored byte-for-byte at `audio-restoration.warrant`), validated with `warrant-grammar --test v0_compat` and `warrant-oracle check`.
- Verified with `cargo clippy --locked -p audio-restoration --all-targets -- -D warnings`, debug and `--release` `cargo test --locked -p audio-restoration` (including `MAX_INPUT_FRAMES = 1_048_576` timed `O(N)` throughput tests), `tests/test_hostile_inputs.rs`, and `tests/test_pbt.rs`.
