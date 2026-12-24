# Changelog

## 0.1.0

- Initial TypeScript implementation of `AUD04` (`@coding-adventures/audio-spectral-editor`).
- Implemented `src/error.ts` with all `AUD04` bounds (`MAX_CHANNELS = 16`, `MAX_INPUT_FRAMES = 1_048_576`, `MAX_OUTPUT_FRAMES = 4_194_304`, `MAX_MASKS = 256`, `MAX_FEATHER_BINS = 64`, `MAX_FEATHER_FRAMES = 32`, `MAX_SPOT_RADIUS = 16`, `MAX_FFT_SIZE = 8_192`, `COLA_NORM_FLOOR = 1.0e-3`, `MAX_SAMPLE_AMPLITUDE = 1.0e6`, `SUBNORMAL_THRESHOLD = 1.0e-30`, `MAX_WORK_BUDGET = 268_435_456`, `MAX_FINDER_REGIONS = 65_536`), `SpectralEditorError`, hardened `WorkBudget`, Jury/pole-checked `BiquadCoeffs`/`BiquadState`, prototype-pollution guards, and all 14 Warrant domain helpers.
- Implemented `src/fft.ts` (`rfftScalar`, `irfftScalar`) with iterative radix-2 butterflies and per-stage `WorkBudget` charging.
- Implemented `src/spectral_edit.ts` (`SpectralConfig`, `SpectralRegion`, `SpectralMask`, `SpectralSpotHeal`, `applySpectralMasks`, `applySpectralMasksBlock`, `applySpectralMasksBlockInplace`, `applySpotHeal`, `applySpotHealBlock`, `spectralFreeze`, `spectralMorph`, `hpss`).
- Implemented `src/finders.ts` (`AudioRegion`, `ClipRegion`, `OnsetConfig`, `TruncateSilenceConfig`, `findSilence`, `findSound`, `findClipping`, `phaseCorrelation`, `findOnsets`, `truncateSilence`).
- Implemented `src/loudness.ts` (`ChannelWeights`, `LoudnessConfig`, `LoudnessReport`, `KWeightingFilter`, `resolveChannelWeights`, `measureTruePeak4x`, `measureLoudness`, `normalizeLufs`, `normalizeLufsInplace`).
- Added byte-identical `audio-spectral-editor.warrant`, `required_capabilities.json` (`capabilities: []`), unit tests, hostile-input security tests, and `SplitMix64` property-based tests.
