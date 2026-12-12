# Changelog

## 0.1.0

- Initial `SYN02` release of `synth-fm-wavetable` (`#![forbid(unsafe_code)]`, zero external dependencies).
- Implemented 6-operator FM / PM engine (`FmVoice`, `FmConfig`, `FmOperatorConfig`) with all 32 DX7 algorithms, custom `6x6` modulation matrix, 2-sample averaged self-feedback (`|fb| <= 1.0`), key-rate scaling, velocity sensitivity, and 5-stage/ADSR operator envelopes.
- Implemented band-limited mip-mapped wavetable engine (`WavetableBank`, `WavetableVoice`, `WavetableConfig`) using load-time iterative radix-2 FFT/IFFT harmonic-truncated mip-maps, 2D morphing, Linear/Cubic Hermite interpolation, unison (`1..=8`) with stereo spread, phase distortion, wavefolder, and spectral tilt.
- Implemented deterministic 64-voice polyphonic allocator (`VoiceAllocator`, `StealPolicy`) with MPE channel isolation, polyphonic key aftertouch, LFO modulation, and strictly transactional `FmWavetableSynth::render_block`.
- Added `SYN02-fm-and-wavetable-synth.md`, `synth-fm-wavetable.warrant`, `tests/hostile_inputs.rs`, and `tests/test_pbt.rs` covering CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, CWE-681, and CWE-835.
