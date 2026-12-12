# @coding-adventures/synth-fm-wavetable

Pure, deterministic, zero-dependency 6-operator FM/PM and band-limited FFT mip-mapped wavetable polyphonic synthesizer (`SYN02`) for TypeScript (`Float64Array`).

## Architecture

- **6-Operator FM / PM Engine (`fm`)**: All 32 classic DX7-style routing algorithms (`1..=32`) plus custom `6x6` modulation matrix, Ratio / Fixed-Hz tuning, cents detune, velocity sensitivity, key-rate scaling, 5-stage DX-style / ADSR operator envelopes, and 2-sample averaged self-feedback (`|fb| <= 1.0`).
- **Band-Limited Mip-Mapped Wavetable Engine (`wavetable`)**: Load-time iterative radix-2 FFT harmonic-truncated mip-map pyramid (`N_frames <= 64`, `frameLen <= 4096` power-of-two), smooth 2D morphing (frame crossfade + `Linear` / `CubicHermite` sample interpolation), unison (`1..=8`) with stereo spread, phase distortion, bounded sinusoidal wavefolder, and 1-pole spectral tilt.
- **Polyphonic Voice Allocator & Hybrid Synth (`voice`, `synth`)**: Up to 64 voices with deterministic steal policies (`Oldest`, `Quietest`, `Lowest`, `Highest`), per-channel MPE state isolation (`±96` semitones pitch bend, channel/polyphonic aftertouch, CC74), per-voice LFO, and strictly transactional `FmWavetableSynth.renderBlock`.

## Usage

```ts
import { FmWavetableSynth, defaultSynthConfig } from "@coding-adventures/synth-fm-wavetable";

const synth = FmWavetableSynth.create(48_000, defaultSynthConfig());
synth.noteOn(0, 60, 0.85);
const left = new Float64Array(256);
const right = new Float64Array(256);
synth.renderBlock(left, right);
```

## Security & Hardening

- Zero runtime dependencies (`dependencies: {}`) and empty `required_capabilities.json` (`[]`).
- ES2022 `#private` fields/methods and `WeakMap` internal views (zero `private`/`protected` keyword leakage).
- Genuine `Float64Array` checks with `ArrayBuffer` overlap/aliasing rejection, pre-FTZ bounds checking, CWE-1321 own-property validation (`readOwn`), CWE-400 resource caps, zero recursion (CWE-674), zero regular expressions (CWE-1333), and transactional `renderBlock` atomicity.
