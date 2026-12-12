# daw-time-fx

Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency studio time-based
and modulation DSP processors for the DAW audio engine (`DAW06`):

- **Modulated Stereo & Ping-Pong Tape Delay** (`TapeDelay`, `TapeDelayConfig`,
  `DelayMode`): 4-point cubic Hermite interpolation up to `MAX_DELAY_SECONDS = 10.0`,
  bounded feedback (`|g| <= 0.995`) with proved energy decay, optional LFO
  wow/flutter modulation, 1-pole tape damping lowpass, `tanh` soft saturation,
  and FTZ denormal flushing (`1e-30`).
- **Multi-Voice Chorus** (`Chorus`, `ChorusConfig`): Stereo/multichannel
  multi-voice (`MAX_VOICES = 8`) modulated fractional delay lines, phase spread,
  bounded feedback, wet/dry mix, and FTZ.
- **Through-Zero Flanger** (`ThroughZeroFlanger`, `ThroughZeroFlangerConfig`):
  Dual delay lines (reference + modulated) crossing through zero relative delay,
  optional polarity inversion, bounded feedback (`|g| <= 0.995`), and FTZ.
- **All-Pass Phaser** (`Phaser`, `PhaserConfig`): Cascaded 1st-order bilinear
  all-pass stages (`MAX_STAGES = 16`), exponential LFO sweep across bounded Hz
  range (`< 0.495 * sample_rate_hz`), bounded feedback (`|g| <= 0.995`), and FTZ.
- **Algorithmic Reverb** (`FdnReverb`, `FdnReverbConfig`, `FdnMatrix`):
  8-channel unitary Hadamard/Householder Feedback Delay Network with mutually
  prime delay lengths scaled by sample rate and room size, bounded RT60 decay
  and high-frequency damping, proved passive/decaying energy, optional pre-delay,
  and FTZ.

## Example

```rust
use daw_time_fx::{
    Chorus, ChorusConfig, DelayMode, FdnMatrix, FdnReverb, FdnReverbConfig, Phaser,
    PhaserConfig, TapeDelay, TapeDelayConfig, ThroughZeroFlanger, ThroughZeroFlangerConfig,
};

let sr = 48_000.0;
let mut delay = TapeDelay::new(
    sr,
    2,
    TapeDelayConfig {
        mode: DelayMode::PingPong,
        delay_seconds: 0.25,
        feedback: 0.45,
        mix: 0.35,
        ..TapeDelayConfig::default()
    },
)
.unwrap();

let mut chorus = Chorus::new(sr, 2, ChorusConfig::default()).unwrap();
let mut flanger = ThroughZeroFlanger::new(sr, 2, ThroughZeroFlangerConfig::default()).unwrap();
let mut phaser = Phaser::new(sr, 2, PhaserConfig::default()).unwrap();
let mut reverb = FdnReverb::new(
    sr,
    2,
    FdnReverbConfig {
        matrix: FdnMatrix::Hadamard,
        rt60_seconds: 1.8,
        mix: 0.25,
        ..FdnReverbConfig::default()
    },
)
.unwrap();

let mut left = vec![0.25_f64; 512];
let mut right = vec![-0.25_f64; 512];
let mut chans = [left.as_mut_slice(), right.as_mut_slice()];
chorus.process_block(&mut chans).unwrap();
flanger.process_block(&mut chans).unwrap();
phaser.process_block(&mut chans).unwrap();
delay.process_block(&mut chans).unwrap();
reverb.process_block(&mut chans).unwrap();
```

## Security & Assurance

- `#![forbid(unsafe_code)]`, `required_capabilities.json`: `[]`
- Hardened against CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, and CWE-681
  with strict transactional error atomicity and extreme finite sample safety.
- Verified with Clippy (`-D warnings`), `tests/test_hostile_inputs.rs`, and
  `tests/test_pbt.rs` (inline SplitMix64).
