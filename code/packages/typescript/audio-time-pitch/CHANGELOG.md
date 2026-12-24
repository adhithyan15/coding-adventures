# Changelog

## 0.1.0

- Initial TypeScript implementation of `AUD02` (`@coding-adventures/audio-time-pitch`).
- Implemented `error.ts`: all AUD02 constants, `TimePitchError`, hardened `WorkBudget`, `RingFloat64` circular queue, `Float64Array` validation/interleaving helpers, raw-bounds-before-FTZ validators, and exact-domain Warrant operations (`validateSampleRate`, `validateChannels`, `validateTimeRatioMilli`, `validatePitchMilli`, `validateFrameSize`, `validateSearchWindow`, `validateInputFrames`, `checkedOutputFramesU64`, `chargeWorkBudget`, `clampSampleMicro`, `flushSubnormalAbs`).
- Implemented `fft.ts`: self-contained iterative radix-2 real-input `rfftScalar` and `irfftScalar` on `Float64Array` with `WorkBudget` accounting.
- Implemented `wsola.ts`: `WsolaConfig` and streaming-safe `WsolaTimeStretcher` with periodic Hann COLA, bounded NCC similarity search on flat candidate slices, `Float64Array` output, and atomic rollback on error.
- Implemented `vocoder.ts`: `WindowType`, `PhaseVocoderConfig`, `PhaseVocoder`, `PitchShifterConfig`, and `PitchShifter` with Laroche & Dolson `O(N)` two-pass identity phase-locking, spectral-flux transient reset, cepstral formant preservation, 16-tap Hann-windowed sinc resampling, and atomic rollback on error.
- Implemented `warp.ts`: `BeatAnchor`, `VarispeedResampler`, `varispeedResample`, `varispeedRamp`, `tempoRampWarp`, and `beatSyncWarp` sharing a single `WorkBudget` across blocks/segments.
- Implemented `processor.ts`: `TimePitchMode`, `TimePitchConfig`, `TimePitchProcessor` (`process`, `flush`, `reset`, `renderOffline`, `renderOfflineWav`), and `measurePeakFrequencyHz`.
- Added byte-identical `audio-time-pitch.warrant`, `required_capabilities.json`, unit tests (`tests/test_unit.ts`), hostile-input security tests (`tests/test_hostile_inputs.ts`), and `SplitMix64` property-based tests (`tests/test_pbt.ts`).
