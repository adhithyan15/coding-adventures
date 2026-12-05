# daw-eq-dynamics

Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency studio EQ,
dynamics, and loudness metering primitives for the DAW audio engine (`DAW05`):

- **8-Band Parametric EQ** (`ParametricEq`, `EqBand`, `EqBandType`, `EqTopology`):
  `Hpf`, `Lpf`, `Bandpass`, `Notch`, `Peaking`, `LowShelf`, and `HighShelf` across
  both **ZDF State-Variable (TPT SVF)** and **DFII-T Biquad** topologies with
  proved pole stability (`|p| < 1`), Nyquist guard (`0 < freq_hz < 0.495 * fs`),
  `Q > 0`, bounded gain (`[-36.0, +36.0] dB`), and FTZ denormal flushing (`1e-30`).
- **VCA / RMS Compressor** (`Compressor`, `CompressorConfig`, `DetectionMode`):
  Peak or RMS detection, threshold dB, ratio (`1.0..=100.0`), soft knee
  (`0.0..=48.0 dB`), attack/release ms, makeup gain dB, optional external
  sidechain slice, bounded lookahead (`0.0..=50.0 ms`), and multichannel linked
  detection.
- **Brickwall Lookahead Limiter** (`LookaheadLimiter`, `LookaheadLimiterConfig`):
  Bounded lookahead (`<= 50 ms`), ceiling dBFS, and closed-form 4x polyphase
  true-peak ceiling enforcement (`post.true_peak <= ceiling_linear + 1e-9`).
- **Noise Gate / Expander** (`NoiseGate`, `NoiseGateConfig`): Threshold dB,
  expansion ratio, hysteresis dB, attack/hold/release ms, and floor/range dB.
- **ITU-R BS.1770 Loudness & True-Peak Meter** (`LoudnessMeter`,
  `LoudnessSnapshot`): K-weighting pre-filter (exact 48 kHz + bilinear-warped
  general sample rates), 400 ms momentary, 3 s short-term, integrated gated LUFS,
  RMS, and 4x polyphase True-Peak.

## Example

```rust
use daw_eq_dynamics::{
    Compressor, CompressorConfig, DetectionMode, EqBand, EqBandType, EqTopology,
    LookaheadLimiter, LookaheadLimiterConfig, LoudnessMeter, ParametricEq,
};

let mut eq = ParametricEq::new(
    48_000.0,
    2,
    &[
        EqBand {
            enabled: true,
            band_type: EqBandType::Hpf,
            topology: EqTopology::ZdfSvf,
            freq_hz: 80.0,
            q: 0.707,
            gain_db: 0.0,
        },
        EqBand {
            enabled: true,
            band_type: EqBandType::Peaking,
            topology: EqTopology::BiquadDf2t,
            freq_hz: 1_000.0,
            q: 1.5,
            gain_db: 3.0,
        },
    ],
)
.unwrap();

let mut comp = Compressor::new(
    48_000.0,
    2,
    CompressorConfig {
        mode: DetectionMode::Rms,
        threshold_db: -18.0,
        ratio: 4.0,
        knee_db: 6.0,
        attack_ms: 10.0,
        release_ms: 80.0,
        makeup_db: 2.0,
        lookahead_ms: 2.0,
        ..CompressorConfig::default()
    },
)
.unwrap();

let mut limiter = LookaheadLimiter::new(
    48_000.0,
    2,
    LookaheadLimiterConfig::default(),
)
.unwrap();

let mut meter = LoudnessMeter::new(48_000.0, 2).unwrap();

let mut left = vec![0.4_f64; 512];
let mut right = vec![0.4_f64; 512];
{
    let mut chans = [left.as_mut_slice(), right.as_mut_slice()];
    eq.process_block(&mut chans).unwrap();
    comp.process_block(&mut chans, None).unwrap();
    limiter.process_block(&mut chans).unwrap();
}
let snap = meter.process_block(&[&left, &right]).unwrap();
assert!(snap.true_peak <= limiter.ceiling_linear() + 1.0e-9);
```

## Security & Assurance

- `#![forbid(unsafe_code)]`, `required_capabilities.json`: `[]`
- Explicit CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, and CWE-681 hardening.
- Verified with Clippy (`-D warnings`), `tests/test_hostile_inputs.rs`, and
  `tests/test_pbt.rs` (SplitMix64 property-based tests).
