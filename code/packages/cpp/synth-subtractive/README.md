# synth-subtractive (C++)

**Polyphonic Subtractive Synthesizer** — self-contained header-only pure ISO C++17 (`ca::synth_subtractive`).

Faithful C++17 implementation matching the Rust [`synth-subtractive`](../../rust/synth-subtractive) (`SYN01`) specification and warrant.

## Features

- **PolyBLEP / PolyBLAMP Unison Oscillators (`PolyBlepOscillator`)**: `Saw`, `Square` (PWM `0.05..=0.95`), `Triangle`, `Sine`, `SubOsc`, and deterministic `SplitMix64` `Noise` with up to `MAX_UNISON` (`8`) stereo unison voices.
- **Resonant ZDF SVF & 24 dB/oct 4-Pole ZDF Ladder Filters (`ZdfSvfFilter`, `LadderFilter`)**: `Lowpass`, `Highpass`, `Bandpass`, `Notch`, bounded cutoff (`20.0..=0.45 * sr`), overflow-safe `tanh` saturation, Lyapunov passive decay, and FTZ (`1.0e-30`) hygiene.
- **Per-Voice Envelopes & LFO (`AdsrEnvelope`, `Lfo`)**: ADSR with zero-duration guards and deterministic `SplitMix64` Sample-and-Hold LFO.
- **Polyphonic Voice Allocator & Synth Engine (`VoiceAllocator`, `SubtractiveSynth`)**: Up to `MAX_VOICES` (`64`) voices, `Oldest`/`Quietest`/`Lowest`/`Highest` steal policies, MPE expression, and transactional stereo `render_block`.
- **Zero-CVE Family-1..4 hardened**: Pre-scan pointer/length/overlap validation, heap-allocated voice banks (`-Wframe-larger-than=16384`), and Rule-of-5 `= default` copy/move paired with volatile-zeroing `noexcept` destructors.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
