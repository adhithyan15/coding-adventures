# daw-envelope-lfo

Pure, deterministic, `#![forbid(unsafe_code)]` modulation primitives for the DAW
audio engine (`DAW01`):

- **DAHDSR Envelope** (`DahdsrEnvelope`): Delay, Attack, Hold, Decay, Sustain,
  Release stages with `Linear`, `Exponential`, and `Logarithmic` curve shapes,
  `Retrigger` / `Legato` / `Steal` voice-trigger modes, and sample-accurate
  `next_sample` / `process_block`.
- **Multi-Stage Breakpoint Envelope** (`MsegEnvelope`): Up to `MAX_STAGES = 32`
  breakpoints with monotonic time validation, per-segment curve shapes, and
  optional sustain and loop segments.
- **LFO Engine** (`LfoEngine`): `Sine`, `Triangle`, `SawUp`, `SawDown`,
  `Square`, and deterministic `SplitMix64` `SampleAndHold`, supporting Hz or
  tempo-synced (`BPM` + `TempoDivision`) rates, phase offset, unipolar/bipolar
  polarity, and `reset_phase`.
- **Zipper-Free Parameter Smoothers** (`OnePoleSmoother`, `LinearRampSmoother`):
  Glitch-free parameter interpolation with Flush-to-Zero (FTZ) subnormal
  flushing and zero-duration guards.
- **Acyclic Modulation Matrix** (`ModulationMatrix`): Directed modulation
  routing up to `MAX_MOD_ROUTES = 128` with finite depth clamping and iterative
  Kahn topological sort rejecting modulation cycles fail-closed.

## Example

```rust
use daw_envelope_lfo::{
    CurveShape, DahdsrConfig, DahdsrEnvelope, LfoConfig, LfoEngine, LfoPolarity, LfoRate,
    LfoWaveform, TriggerMode,
};

let mut env = DahdsrEnvelope::new(
    48_000.0,
    DahdsrConfig {
        delay_seconds: 0.0,
        attack_seconds: 0.01,
        hold_seconds: 0.0,
        decay_seconds: 0.05,
        sustain_level: 0.7,
        release_seconds: 0.1,
        attack_curve: CurveShape::Linear,
        decay_curve: CurveShape::Exponential,
        release_curve: CurveShape::Exponential,
        trigger_mode: TriggerMode::Retrigger,
    },
)
.unwrap();

env.note_on();
let first = env.next_sample();
assert!(first >= 0.0 && first <= 1.0);

let mut lfo = LfoEngine::new(
    48_000.0,
    LfoConfig {
        waveform: LfoWaveform::Sine,
        rate: LfoRate::Hz(2.0),
        phase_offset: 0.0,
        polarity: LfoPolarity::Bipolar,
        seed: 0xDA01_0001,
    },
)
.unwrap();
let mod_val = lfo.next_sample();
assert!((-1.0..=1.0).contains(&mod_val));
```

## Verification

```bash
cargo clippy --locked -p daw-envelope-lfo --all-targets -- -D warnings
cargo test --locked -p daw-envelope-lfo
```
