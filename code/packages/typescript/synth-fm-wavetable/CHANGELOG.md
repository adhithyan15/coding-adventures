# Changelog

## 0.1.0

- Initial `SYN02` TypeScript release of `@coding-adventures/synth-fm-wavetable` (`Float64Array`, zero external runtime dependencies).
- Implemented 6-operator FM / PM engine (`FmVoice`, `FmPatchConfig`, `FmOperatorConfig`) with all 32 DX7 algorithms, custom `6x6` modulation matrix, 2-sample averaged self-feedback (`|fb| <= 1.0`), key-rate scaling, velocity sensitivity, and 5-stage/ADSR operator envelopes.
- Implemented band-limited mip-mapped wavetable engine (`WavetableBank`, `WavetableVoiceState`, `WavetableConfig`) using load-time iterative radix-2 FFT/IFFT harmonic-truncated mip-maps, 2D morphing, `Linear` / `CubicHermite` interpolation, unison (`1..=8`) with stereo spread, phase distortion, wavefolder, and spectral tilt.
- Implemented deterministic 64-voice polyphonic allocator (`VoiceAllocator`, `StealPolicy`) with MPE channel isolation, polyphonic key aftertouch, LFO modulation, and strictly transactional `FmWavetableSynth.renderBlock`.
- Added Zero-CVE hardening (`#private` encapsulation, `readOwn` CWE-1321 protection, `safeText`/`safeFormatValue`, genuine `Float64Array` & aliasing guards, pre-FTZ bounds validation), `tests/synth.test.ts`, `tests/hostile_inputs.test.ts`, and `tests/pbt.test.ts`.
