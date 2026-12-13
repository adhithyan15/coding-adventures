# synth-fm-wavetable (C++)

**SYN02 — 6-Operator FM / PM & Band-Limited Mip-Mapped Wavetable Synthesizer** — header-only, self-contained pure ISO C++17 (zero `<cmath>` / `-lm`) in namespace `ca::synth_fm_wavetable`.

Faithful C++17 implementation matching the Rust [`synth-fm-wavetable`](../../rust/synth-fm-wavetable) and C [`synth-fm-wavetable`](../../c/synth-fm-wavetable) contracts.

## Architecture

- **6-Operator FM / PM Engine (`FmVoice`, `FmPatchConfig`, `FmOperatorConfig`)**: 32 classic DX7-style routing algorithms (`1..=32`) plus validated custom `6x6` modulation matrix, ratio/fixed-Hz tuning, cents detune, velocity sensitivity, key-rate scaling, 5-stage/ADSR operator envelopes (`OperatorEnvelope`), and 2-sample averaged self-feedback (`|fb| <= 1.0`).
- **Band-Limited Mip-Mapped Wavetable Engine (`WavetableBank`, `WavetableVoiceState`, `WavetableConfig`)**: Load-time iterative radix-2 FFT harmonic-truncated mip-map pyramid (`N_frames <= 64`, `frame_len <= 4096` power-of-two), smooth 2D morphing (frame crossfade + Linear / Cubic Hermite sample interpolation), unison (`1..=8`) with stereo spread, phase distortion, bounded sinusoidal wavefolder, and 1-pole spectral tilt.
- **Polyphonic Voice Allocator & Hybrid Synth (`VoiceAllocator`, `FmWavetableSynth`)**: Up to 64 voices with deterministic steal policies (`Oldest`, `Quietest`, `Lowest`, `Highest`), per-channel MPE state isolation (`±96` semitones pitch bend, channel/polyphonic aftertouch, CC74), per-voice LFO (`Lfo`), and strictly transactional `render_block`.
- **Zero-CVE & Family-1 hardened**: pre-flight pointer, enum, capacity, and channel-overlap checks before scans; checked `std::size_t` arithmetic; `noexcept` volatile-zeroing destructors paired with `= default` Rule-of-5 copy/move; FTZ (`1.0e-30`) + `-0.0` canonicalization; pure IEEE-754 math helpers.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
