# synth-subtractive (C)

**Polyphonic Subtractive Synthesizer** — self-contained pure ISO C17 (zero `<math.h>` / `-lm`).

Faithful C17 implementation matching the Rust [`synth-subtractive`](../../rust/synth-subtractive) (`SYN01`) specification and warrant.

## Features

- **PolyBLEP / PolyBLAMP Unison Oscillators (`syn_osc_t`)**: `Saw`, `Square` (PWM `0.05..=0.95`), `Triangle`, `Sine`, `SubOsc`, and deterministic `SplitMix64` `Noise` with up to `SYN_MAX_UNISON` (`8`) stereo unison voices.
- **Resonant ZDF SVF & 24 dB/oct 4-Pole ZDF Ladder Filters (`syn_svf_t`, `syn_ladder_t`)**: `Lowpass`, `Highpass`, `Bandpass`, `Notch`, bounded cutoff (`20.0..=0.45 * sr`), overflow-safe `tanh` saturation, passive Lyapunov decay, and FTZ (`1.0e-30`) hygiene.
- **Per-Voice Envelopes & LFO (`syn_adsr_t`, `syn_lfo_t`)**: ADSR with zero-duration guards and deterministic `SplitMix64` Sample-and-Hold LFO.
- **Polyphonic Voice Allocator & Synth Engine (`syn_voice_alloc_t`, `syn_synth_t`)**: Up to `SYN_MAX_VOICES` (`64`) voices, `Oldest`/`Quietest`/`Lowest`/`Highest` steal policies, MPE expression (`velocity`, `aftertouch`, `CC74`, `±96` semitone pitch bend), and transactional stereo `syn_synth_render_block`.
- **Zero-CVE Family-1..4 hardened**: Pre-scan NULL/bounds/overlap checks, `memset` + field-by-field structural equality, heap-allocated voice banks (`-Wframe-larger-than=16384`), and volatile zero-on-destroy with idempotent `NULL`ing.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
