# Changelog

## 0.1.0

- Initial TypeScript implementation of `AUD09` (`@coding-adventures/audio-midi-editing`).
- Implemented `src/error.ts` and `src/budget.ts` with all `AUD09` resource caps (`MAX_EVENTS = 500000`, `MAX_TRACKS = 128`, `MAX_CHORD_VOICES = 16`, `MAX_GROOVE_STEPS = 1024`, `MAX_CURVE_POINTS = 500000`, `MAX_INTERP_POINTS = 500000`, `MAX_AUDIO_SAMPLES = 16777216`, `MIN_PPQN = 1`, `MAX_PPQN = 32767`, `MIN_BPM = 1.0`, `MAX_BPM = 1000.0`, `MIN_SAMPLE_RATE_HZ = 1000.0`, `MAX_SAMPLE_RATE_HZ = 192000.0`, `MAX_TICK = 1000000000000`, `MAX_WORK_BUDGET = 268435456`, `MAX_ALLOC_BYTES = 67108864`, `SUBNORMAL_THRESHOLD = 1e-30`), `MidiEditError`, hardened `WorkBudget` (`WeakSet` brand, zeroed on exhaustion, no rollback), prototype-pollution & TOCTOU guards (`assertPlainRecord`, `readOwnProp`, `copyDenseArray`, `isRealUint8Array`, `isRealFloat64Array`), and FTZ/finite float canonicalization.
- Implemented `src/warrant_ops.ts` with all 8 exact `bigint` (`U64` / `Nat`) Warrant v1 operations matching `audio-midi-editing.warrant`.
- Implemented `src/note.ts` with self-contained SMF Type 0/1/2 + VLQ + MPE zone/RPN codecs, `PianoRollNote`, `notesToMidiFile`, and `midiTrackToNotes`.
- Implemented `src/quantize.ts` (`GridDivision`, `TupletRatio`, `GrooveStep`, `GrooveTemplate`, `gridTicksChecked`, `quantizeTickSwungChecked`, `quantizeAndApplyGroove`).
- Implemented `src/rng.ts` (`BigInt` `SplitMix64`) and `src/humanize.ts` (`HumanizeConfig`, `humanizeNotes`).
- Implemented `src/chord_arp.ts` (`ChordQuality`, `generateChord`, `ArpDirection`, `ArpConfig`, `arpeggiate`).
- Implemented `src/scale_snap.ts` (Western 12-TET scales and 22-Shruti / Thaat / Melakarta / Raga microtonal MPE snapping via `snapNotesToScale` / `scaleSnap`).
- Implemented `src/curve.ts` (strictly iterative stack-based RDP `thinCurveRdp` with `rdpStepBudgetNat` loop bounds, `interpolateCurve`, `resampleCurveUniform`).
- Implemented `src/transcribe.ts` (streaming spectral flux + Haar DWT `detectOnsets`, iterative `yinPitch` & `hpsPitch` with Nyquist validation and capped FFT caches, `frequencyToNote`, `rmsEnergy`, `transcribeAudioToNotes`, `transcribeFramesToNotes`).
- Added byte-identical `audio-midi-editing.warrant`, `required_capabilities.json` (`capabilities: []`), unit tests, zero-CVE hostile-input tests, and `SplitMix64` property-based tests.
