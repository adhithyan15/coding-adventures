# coding-adventures-synth-fm-wavetable

Pure Python parity port of `SYN02` (`synth-fm-wavetable`): 6-operator DX7-style FM/PM and band-limited FFT mip-mapped wavetable polyphonic synthesizer.

## Features

- **6-Operator FM / PM Engine (`FmVoice`, `FmPatchConfig`, `FmRouting`)**: All 32 classic DX7 routing algorithms (`1..=32`) plus validated custom `6x6` modulation matrix (`CustomFmRouting`), Ratio/Fixed-Hz tuning, cents detune, velocity sensitivity, key-rate scaling, and 2-sample averaged self-feedback suppressing Nyquist hunting.
- **5-Stage Operator Envelope & LFO (`OperatorEnvelope`, `Lfo`)**: `Delay -> Attack -> Decay1 -> Decay2 -> Sustain -> Release` envelope (with `.adsr()` helper) and `Sine`/`Triangle`/`Saw`/`Square` per-voice LFO.
- **Band-Limited Mip-Mapped Wavetable Engine (`WavetableBank`, `WavetableVoiceState`)**: Load-time iterative radix-2 Cooley-Tukey FFT/IFFT mip-map pyramid (`1..=64` frames, power-of-two `64..=4096` samples), Nyquist-safe octave band selection and crossfading, `Linear`/`CubicHermite` interpolation, up to `MAX_UNISON = 8` stereo unison voices, CZ phase distortion, sinusoidal wavefolder, and 1-pole spectral tilt.
- **Polyphonic Voice Allocator & Synth (`VoiceAllocator`, `FmWavetableSynth`)**: Up to `MAX_VOICES = 64` voices, deterministic `Oldest`/`Quietest`/`Lowest`/`Highest` stealing, per-channel MPE isolation (pitch bend `±96` semitones, channel/polyphonic aftertouch, CC#74), and transactional `render_block`.
- **Zero-CVE Pure Computation**: Zero third-party runtime dependencies, zero regexes (**CWE-1333**), zero recursion (**CWE-674**), explicit numeric/list/aliasing validation (**CWE-20 / CWE-190 / CWE-400 / CWE-681**), and `capabilities: []`.

## Usage

```python
from synth_fm_wavetable import FmWavetableSynth, SynthConfig

synth = FmWavetableSynth(48_000.0, SynthConfig())
synth.note_on(0, 60, 0.9)
synth.set_pitch_bend(0, 2.0)
left = [0.0] * 256
right = [0.0] * 256
synth.render_block(left, right)
```
