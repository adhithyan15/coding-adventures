# synth-fm-wavetable

Zero-dependency, `#![forbid(unsafe_code)]`, real-time-safe 6-operator FM/PM and band-limited mip-mapped wavetable polyphonic synthesizer implementing spec [`SYN02`](../../../specs/SYN02-fm-and-wavetable-synth.md).

## Architecture

- **6-Operator FM / PM Engine (`fm`)**: 32 classic DX7-style routing algorithms (`1..=32`) plus custom `6x6` modulation matrix, ratio/fixed-Hz tuning, cents detune, velocity sensitivity, key-rate scaling, 5-stage/ADSR operator envelopes, and 2-sample averaged self-feedback (`|fb| <= 1.0`).
- **Band-Limited Mip-Mapped Wavetable Engine (`wavetable`)**: Load-time radix-2 FFT harmonic-truncated mip-map pyramid (`N_frames <= 64`, `frame_len <= 4096` power-of-two), smooth 2D morphing (frame crossfade + Linear / Cubic Hermite sample interpolation), unison (`1..=8`) with stereo spread, phase distortion, bounded sinusoidal wavefolder, and 1-pole spectral tilt.
- **Polyphonic Voice Allocator & Hybrid Synth (`voice`, `synth`)**: Up to 64 voices with deterministic steal policies (`Oldest`, `Quietest`, `Lowest`, `Highest`), per-channel MPE state isolation (`±96` semitones pitch bend, channel/polyphonic aftertouch, CC74), per-voice LFO, and transactional `render_block`.

## Usage

```rust
use synth_fm_wavetable::{FmWavetableSynth, SynthConfig};

let mut synth = FmWavetableSynth::new(48_000.0, SynthConfig::default()).unwrap();
synth.note_on(0, 60, 0.85).unwrap();
let mut left = [0.0_f64; 256];
let mut right = [0.0_f64; 256];
synth.render_block(&mut left, &mut right).unwrap();
```
