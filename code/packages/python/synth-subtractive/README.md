# coding-adventures-synth-subtractive

Pure Python parity port of `SYN01` (`synth-subtractive`): polyphonic subtractive synthesizer engine with band-limited PolyBLEP/PolyBLAMP oscillators, stereo unison, resonant ZDF SVF and 24 dB/oct Ladder filters, ADSR/LFO modulation, and MPE expression.

## Features

- **PolyBLEP / PolyBLAMP Oscillators & Unison (`PolyBlepOscillator`)**: Band-limited `Saw`, `Square` (PWM `0.05..=0.95`), `Triangle`, `Sine`, `SubOsc`, and deterministic `SplitMix64` `Noise`, with up to `MAX_UNISON = 8` stereo detuned voices.
- **ZDF SVF & 24 dB/oct Ladder Filters (`ZdfSvfFilter`, `LadderFilter`)**: `Lowpass`, `Highpass`, `Bandpass`, and `Notch` modes with overflow-safe `tanh` saturation, passive Lyapunov decay, and FTZ (`1.0e-30`) coefficient/state hygiene.
- **Envelopes & LFO (`AdsrEnvelope`, `Lfo`)**: Exponential decay/release ADSR and multi-waveform LFO including deterministic `SampleAndHold`.
- **Polyphonic Voice Allocator & Synth (`VoiceAllocator`, `SubtractiveSynth`)**: Up to `MAX_VOICES = 64` voices, deterministic `Oldest`/`Quietest`/`Lowest`/`Highest` stealing, MPE pitch bend (`±96` semitones), channel/key aftertouch, CC#74 brightness, and strictly transactional `render_block`.
- **Zero-CVE Pure Computation**: Zero third-party runtime dependencies, zero regexes (**CWE-1333**), zero recursion (**CWE-674**), explicit numeric/list/aliasing validation (**CWE-20 / CWE-190 / CWE-400**), and `capabilities: []`.

## Usage

```python
from synth_subtractive import SubtractiveSynth, SubtractiveSynthConfig

synth = SubtractiveSynth(48_000.0, SubtractiveSynthConfig())
synth.note_on(0, 60, 0.9)
synth.set_pitch_bend(0, 12.0)
left = [0.0] * 256
right = [0.0] * 256
synth.render_block(left, right)
```
