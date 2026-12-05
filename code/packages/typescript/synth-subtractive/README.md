# @coding-adventures/synth-subtractive

Pure, deterministic, zero-dependency polyphonic subtractive synthesizer (`SYN01`) for TypeScript (`Float64Array`).

## Features

- **PolyBLEP / PolyBLAMP Oscillators & Unison (`PolyBlepOscillator`, `OscWaveform`)**: `Saw`, `Square` (PWM `0.05..=0.95`), `Triangle`, `Sine`, `SubOsc`, and deterministic `SplitMix64` `Noise`, with up to `MAX_UNISON = 8` equal-power stereo unison voices and symmetric detune (`0.0..=1200.0` cents).
- **Resonant ZDF SVF & 24 dB/oct Ladder Filters (`ZdfSvfFilter`, `LadderFilter`, `FilterMode`)**: `Lowpass`, `Highpass`, `Bandpass`, `Notch`, bounded cutoff (`20.0..=0.45 * sr`), `safeTanh` nonlinear saturation (`drive` `0.1..=10.0`), Lyapunov passive decay on `ZdfSvfFilter`, sector-bounded stability on `LadderFilter`, and FTZ (`1e-30`) denormal flushing.
- **ADSR Envelopes & LFO (`AdsrEnvelope`, `Lfo`)**: Sample-accurate exponential decay/release ADSR with zero-duration guards, plus deterministic `Lfo` (`Sine`, `Triangle`, `Saw`, `Square`, `SampleAndHold`).
- **Deterministic Polyphonic Voice Allocator & Synth Engine (`VoiceAllocator`, `StealPolicy`, `SubtractiveSynth`)**: Up to `MAX_VOICES = 64` voices, deterministic stealing (`Oldest`, `Quietest`, `Lowest`, `Highest`), MPE expression (`velocity`, channel & polyphonic `aftertouch`, `CC74`, `±96` semitone pitch bend), and transactional stereo `renderBlock(left, right)`.

## Usage

```ts
import {
  SubtractiveSynth,
  defaultSubtractiveSynthConfig,
} from "@coding-adventures/synth-subtractive";

const synth = new SubtractiveSynth(48_000, defaultSubtractiveSynthConfig());
synth.noteOn(0, 60, 0.9);
synth.setPitchBend(0, 2.0);
synth.setCc74(0, 0.75);

const left = new Float64Array(256);
const right = new Float64Array(256);
synth.renderBlock(left, right);
```

## Security & Hardening

- Zero runtime dependencies (`dependencies: {}`) and empty `required_capabilities.json` (`[]`).
- ES2022 `#private` encapsulation, `Object.freeze` on immutable enums/snapshots, and `CWE-1321` own-property (`readOwn`) validation.
- Strict `Float64Array` verification (`ArrayBuffer.isView` + `Symbol.toStringTag`) and aliasing/overlap rejection.
- Pre-FTZ numeric bounds checking, `Number.isFinite` / `Number.isSafeInteger` validation, CWE-400 resource caps, zero recursion (CWE-674), zero regular expressions (CWE-1333), and transactional fail-closed atomicity on error.
