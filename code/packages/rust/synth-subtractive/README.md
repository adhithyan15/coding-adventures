# synth-subtractive

Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency polyphonic
subtractive synthesizer in IEEE-754 `f64` (`SYN01`):

- **PolyBLEP / PolyBLAMP Oscillators & Unison** (`PolyBlepOscillator`,
  `PolyBlepOscConfig`, `OscWaveform`):
  - Waveforms: `Saw`, `Square` (PWM duty cycle `0.05..=0.95`), `Triangle`,
    `Sine`, `SubOsc` (half-rate square), and deterministic `SplitMix64` `Noise`.
  - Unison stack (`MAX_UNISON = 8`) with symmetric detune in cents and
    equal-power stereo spread.
- **Resonant ZDF SVF & 24 dB/oct Ladder Filters** (`ZdfSvfFilter`,
  `LadderFilter`, `FilterMode`):
  - `Lowpass`, `Highpass`, `Bandpass`, and `Notch` responses.
  - Bounded cutoff (`20.0..=0.45 * sr`), bounded resonance/drive, overflow-safe
    `tanh` nonlinear saturation, proved stability on all finite inputs, and
    FTZ denormal flushing (`1e-30`).
- **Deterministic Polyphonic Voice Allocator & Synth Engine** (`VoiceAllocator`,
  `StealPolicy`, `SubtractiveSynth`):
  - Up to `MAX_VOICES = 64` voices with `Oldest`, `Quietest`, `Lowest`, and
    `Highest` stealing policies.
  - Per-voice ADSR (amp + filter), LFO (`Sine`, `Triangle`, `Saw`, `Square`,
    `SampleAndHold`), velocity, channel/poly aftertouch, MPE CC#74, and MPE
    pitch bend (`±96` semitones).
  - Strict transactional stereo `render_block`.

## Example

```rust
use synth_subtractive::{
    FilterKind, FilterMode, OscWaveform, StealPolicy, SubtractiveSynth, SubtractiveSynthConfig,
};

let mut synth = SubtractiveSynth::new(
    48_000.0,
    SubtractiveSynthConfig {
        max_voices: 8,
        steal_policy: StealPolicy::Oldest,
        osc1_waveform: OscWaveform::Saw,
        unison_voices: 4,
        unison_detune_cents: 18.0,
        filter_kind: FilterKind::Ladder,
        filter_mode: FilterMode::Lowpass,
        filter_cutoff_hz: 1_500.0,
        filter_resonance: 0.45,
        ..SubtractiveSynthConfig::default()
    },
)
.unwrap();

synth.note_on(0, 60, 0.9).unwrap();
synth.set_pitch_bend(0, 2.0).unwrap();
synth.set_cc74(0, 0.6).unwrap();

let (mut left, mut right) = (vec![0.0; 256], vec![0.0; 256]);
synth.render_block(&mut left, &mut right).unwrap();
```
