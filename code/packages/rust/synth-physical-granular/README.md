# synth-physical-granular

Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency physical modeling
and granular cloud DSP synthesizers for the synthesis engine (`SYN03`):

- **Extended Karplus-Strong Plucked String** (`KarplusStrongString`, `KarplusStrongConfig`):
  Fractional 1st-order Thiran allpass and 4-point centered cubic Lagrange delay
  tuning, 1-pole bridge lowpass damping (`|g| < 1.0`, proved passive Lyapunov
  energy decay via `total_energy_sq()`), pick-position comb filtering (`0.0..=1.0`),
  and continuous pitch-bend / *meend* frequency glides.
- **Bidirectional Digital Waveguide** (`BidirectionalWaveguide`, `BidirectionalWaveguideConfig`):
  Coupled right-going and left-going traveling-wave delay lines with nut/bridge
  reflections, fractional Thiran allpass / cubic Lagrange tuning, pick-position
  excitation, pickup tap, *meend* glides, and proved passive Lyapunov energy decay.
- **Modal Body Resonator Bank** (`ModalResonator`, `ModalMode`):
  Up to `MAX_MODES = 64` damped 2-pole conjugate resonators (`|p| < 1.0`,
  Nyquist guard `freq_hz < 0.495 * sample_rate_hz`, `decay_seconds > 0.0`),
  proved exact per-sample passive energy decay, and FTZ denormal flushing (`1e-30`).
- **Granular Cloud Synthesizer** (`GranularSynth`, `GranularConfig`, `GrainWindow`,
  `GrainInterpolation`):
  Bounded grain scheduler (`MAX_GRAINS = 128`, `MAX_SOURCE_SAMPLES = 16_777_216`),
  Hann / Tukey / Gaussian windows, deterministic `SplitMix64` spray/pitch/pan
  jitter, linear & cubic-Hermite interpolation, overlap-normalized stereo output,
  and FTZ denormal flushing.

## Example

```rust
use synth_physical_granular::{
    BidirectionalWaveguide, BidirectionalWaveguideConfig, GrainWindow, GranularConfig,
    GranularSynth, KarplusStrongConfig, KarplusStrongString, ModalMode, ModalResonator,
};

let sr = 48_000.0;

let mut string = KarplusStrongString::new(sr, KarplusStrongConfig::default()).unwrap();
string.pluck(0.8, 42).unwrap();
let mut string_out = vec![0.0; 256];
string.process_block(None, &mut string_out).unwrap();

let mut waveguide =
    BidirectionalWaveguide::new(sr, BidirectionalWaveguideConfig::default()).unwrap();
waveguide.pluck(0.8, 42).unwrap();
waveguide.set_pitch_bend_semitones(220.0, 2.0, 20.0).unwrap();
let mut wg_out = vec![0.0; 256];
waveguide.process_block(None, &mut wg_out).unwrap();

let mut modal = ModalResonator::new(
    sr,
    &[
        ModalMode { freq_hz: 220.0, decay_seconds: 1.2, amplitude: 0.7 },
        ModalMode { freq_hz: 615.0, decay_seconds: 0.5, amplitude: 0.4 },
    ],
)
.unwrap();
modal.strike(1.0).unwrap();
let mut body_out = vec![0.0; 256];
modal.process_block(&string_out, &mut body_out).unwrap();

let source: Vec<f64> = (0..1024).map(|n| ((n as f64) * 0.05).sin()).collect();
let mut granular = GranularSynth::new(
    sr,
    &source,
    GranularConfig {
        window: GrainWindow::Hann,
        ..GranularConfig::default()
    },
)
.unwrap();
let (mut l, mut r) = (vec![0.0; 256], vec![0.0; 256]);
granular.render_block(&mut l, &mut r).unwrap();
```
