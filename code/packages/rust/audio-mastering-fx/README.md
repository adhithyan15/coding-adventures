# audio-mastering-fx

Pure, deterministic, `#![forbid(unsafe_code)]`, `#![warn(rust_2018_idioms)]`,
zero-ambient-capability mastering DSP suite (`AUD05`) built on `dsp-fft`,
`daw-mixer`, and `daw-eq-dynamics`:

- **4-Band Linkwitz-Riley (LR4) Multiband Compressor / Limiter**
  (`MultibandCompressor`, `MultibandConfig`, `BandCompressorConfig`):
  Self-contained Jury/pole-checked (`|p| < 1.0`) 4th-order Linkwitz-Riley
  (`LP_2^2`, `HP_2^2`) 3-crossover network (`crossover_hz: [f64; 3]`) with
  phase-aligned all-pass compensation (`|H_low + H_mid1 + H_mid2 + H_high| ≈ 1.0`),
  per-band compressor (`threshold_db`, `ratio in [1.0, 20.0]`, `attack_ms`,
  `release_ms`, `makeup_db`, `solo`, `bypass`), and master 4x polyphase
  true-peak safety limiter.
- **31-Band ISO Graphic EQ + Match EQ** (`GraphicEq`, `MatchEq`,
  `SpectralProfile`): Standard 31-band 1/3-octave ISO centers
  (`20 Hz..20 kHz`, safely bypassed above `0.45 * sample_rate_hz`), bounded gain
  `[-18.0, +18.0] dB`, Jury-checked (`|p| < 1.0`) DFII-T peaking biquads, plus
  FFT-based spectral matching with triangular band smoothing.
- **Mid-Side Stereo Imager & Sidechain Auto-Duck** (`MidSideImager`,
  `MidSideImagerConfig`, `AutoDuck`, `AutoDuckConfig`): Exact M/S
  (`M = (L+R)*0.5`, `S = (L-R)*0.5`), bounded `width in [0.0, 2.0]`, optional
  LR4 mono-bass crossover, bit-clean unity bypass, and sidechain attack/hold/release
  envelope ducker (`duck_db in [0.0, 48.0]`).
- **Uniformly Partitioned FFT Overlap-Save Convolution Reverb**
  (`ConvolutionReverb`, `ConvolutionConfig`): `MAX_IR_SAMPLES = 960_000`,
  `MAX_PARTITIONS = 512`, power-of-two `block_size in [64, 4096]`, `O(N log N)`
  via `dsp-fft` (`rfft_scalar` / `irfft_scalar`), `wet_dry in [0.0, 1.0]`,
  and optional L2 `ir_gain_norm`.

## Security & Assurance

- `#![forbid(unsafe_code)]`, `required_capabilities.json`: `"capabilities": []`.
- Hard caps: `MAX_CHANNELS = 16`, `MAX_INPUT_FRAMES = 1_048_576`,
  `MAX_SAMPLE_AMPLITUDE = 1.0e6`, `MAX_WORK_BUDGET = 268_435_456`, FTZ `1e-30`.
- Upfront `WorkBudget` charging on `channels * frames` plus per-inner-loop
  band/partition accounting, `ZeroDivision` on zero divisors, and atomic
  rollback on every error path.
