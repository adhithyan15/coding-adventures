# `@coding-adventures/audio-midi-editing` (`AUD09`)

Pure, deterministic, zero-CVE headless audio/MIDI editing, rhythmic groove/quantize/humanize, chord & arpeggiator generation, Western & 22-Shruti/Raga scale snap, iterative MPE/CC curve thinning & interpolation, and audio-to-MIDI transcription (`"capabilities": []`, zero external runtime dependencies).

## Modules

- **`error.ts` & `budget.ts`**: AUD09 resource caps (`MAX_EVENTS = 500_000`, `MAX_TRACKS = 128`, `MAX_AUDIO_SAMPLES = 16_777_216`, `MAX_WORK_BUDGET = 268_435_456`, `MAX_ALLOC_BYTES = 67_108_864`, `SUBNORMAL_THRESHOLD = 1e-30`), closed `MidiEditError` taxonomy, hardened `WorkBudget` (`WeakSet`-verified, zeroed on exhaustion, no rollback), prototype-pollution & TOCTOU guards (`assertPlainRecord`, `readOwnProp`, `copyDenseArray`, `isRealUint8Array`, `isRealFloat64Array`).
- **`warrant_ops.ts`**: All 8 exact `bigint` (`U64` / `Nat`) Warrant v1 operations matching `audio-midi-editing.warrant`.
- **`note.ts`**: Self-contained Standard MIDI File (`SmfFormat`, `TimeDivision`, `ChannelMessage`, `MidiEvent`, `MidiTrack`, `MidiFile`, `encodeSmf`, `parseSmf`, `encodeVlq`, `decodeVlq`) and MPE zone/RPN codecs (`MpeZoneConfig`, `MpeConfiguration`, `MpeProcessor`, `PianoRollNote`, `notesToMidiFile`, `midiTrackToNotes`).
- **`quantize.ts`**: `GridDivision`, `TupletRatio`, `GrooveStep`, `GrooveTemplate`, `gridTicksChecked`, `quantizeTickSwungChecked`, and `quantizeAndApplyGroove`.
- **`rng.ts` & `humanize.ts`**: Deterministic `BigInt` `SplitMix64` PRNG, `HumanizeConfig`, and `humanizeNotes`.
- **`chord_arp.ts`**: `ChordQuality`, `generateChord`, `ArpDirection`, `ArpConfig`, and `arpeggiate`.
- **`scale_snap.ts`**: Western 12-TET scales (`WesternScale`), self-contained 22-Shruti rational tables (`SHRUTI_RATIOS`), 10 *Thaats*, 72 *Melakartas*, 17 *Ragas*, `ScaleSnapMode`, `TuningOutputMode`, and idempotent `snapNotesToScale` (`scaleSnap`).
- **`curve.ts`**: Strictly iterative stack-based Ramer-Douglas-Peucker (`thinCurveRdp`) with `rdpStepBudgetNat` step caps and `Linear` / `Smoothstep` / `CubicCatmullRom` interpolation (`interpolateCurve`, `resampleCurveUniform`).
- **`transcribe.ts`**: Streaming STFT spectral flux + Haar DWT onset detection (`detectOnsets`), iterative YIN (`yinPitch`) & HPS (`hpsPitch`) with Nyquist validation and capped FFT caches, `frequencyToNote`, `rmsEnergy`, `transcribeAudioToNotes`, and `transcribeFramesToNotes`.

## Usage

```ts
import {
  AudioTranscriptionConfig,
  ChordQuality,
  GridDivision,
  GrooveTemplate,
  ScaleSnapMode,
  TuningOutputMode,
  WesternScale,
  encodeSmf,
  generateChord,
  gridTicksChecked,
  notesToMidiFile,
  quantizeAndApplyGroove,
  snapNotesToScale,
} from "@coding-adventures/audio-midi-editing";

const chord = generateChord(60, ChordQuality.Major7, 0, 0, 480, 1, 100);
const grid = gridTicksChecked(480, GridDivision.Sixteenth);
const grooved = quantizeAndApplyGroove(chord, grid, GrooveTemplate.mpcSwing(grid, 0.5, 1.0));
const snapped = snapNotesToScale(
  grooved,
  ScaleSnapMode.western(0, WesternScale.Major),
  TuningOutputMode.TwelveTetMidi,
);
const smfBytes = encodeSmf(notesToMidiFile(snapped, 480, 120.0));
```
