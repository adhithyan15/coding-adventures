# audio-mixer2d

**ITEM-46** — Pure Tier 0 (`"capabilities": []`), `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]`, 100% pure-integer / fixed-point deterministic 2D game audio mixer and chiptune synthesizer.

## Architecture

* **Fixed-Capacity Deterministic Voice Mixer:** `AudioMixer` holds a fixed array of `MAX_VOICES = 16` voices with zero heap allocation on any path (all voice storage lives inline in `AudioMixer`).
* **Pure-Integer Waveforms:**
  * `Waveform::Square { duty_q8 }` (`duty_q8` in `1..=255`)
  * `Waveform::Triangle`
  * `Waveform::Sawtooth`
  * `Waveform::LfsrNoise` (deterministic 15-bit LFSR stepped on phase wrap)
* **Pure-Integer ADSR Envelope:** `AdsrEnvelope { attack_ticks, decay_ticks, sustain_q15, release_ticks }` operating in `Q15` (`0..=32_767`).
* **Stereo Pan & Soft-Clipped Master Gain:** Per-voice pan (`-128..=127`), mono `render_block(&mut [i16])` and interleaved stereo `render_stereo_block(&mut [i16])` up to `MAX_BLOCK_SAMPLES = 2_048` frames per call, with saturating piecewise-linear soft-clipping.
* **Priority-Based Voice Stealing:** `trigger_voice`, `release_voice`, and `stop_all` with generational `VoiceHandle`s and deterministic lowest-priority / oldest-age voice stealing.
* **Canonical `GAM1` Patch Codec & State Digest:** `encode_patch` / `decode_patch` with bounded little-endian framing, trailing FIPS 180-4 SHA-256 checksum, atomic destination preservation on decode error, and `mixer_digest()`.

## Verification

```powershell
cargo fmt -p audio-mixer2d -- --check
cargo clippy --locked -p audio-mixer2d --all-targets -- -D warnings
cargo test --locked -p audio-mixer2d --release
```
