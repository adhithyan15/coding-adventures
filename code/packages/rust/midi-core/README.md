# midi-core

Pure, deterministic, `#![forbid(unsafe_code)]`, zero-dependency Rust crate implementing **DAW03**: Standard MIDI File (SMF Type 0 / 1 / 2) parsing and encoding, strict 4-byte VLQ codec, MIDI 1.0 + MPE (MIDI Polyphonic Expression) zone/state management and microtonal *meend*/*gamaka* pitch-bend helpers, and exact `u64`/`u128` tempo-map timing conversions.

## Features

- **Strict 4-Byte VLQ (`vlq`)**: `encode_vlq`, `encode_vlq_into`, `decode_vlq`, and `decode_vlq_checked` bounded to 28-bit values (`0..=0x0FFF_FFFF`) and `MAX_VLQ_BYTES = 4`.
- **SMF Codec (`smf`)**: Iterative-only Type 0 / 1 / 2 parser & encoder with `MAX_MIDI_BYTES = 16 MiB`, `MAX_TRACKS = 128`, `MAX_EVENTS = 500_000`, `MAX_SYSEX_BYTES = 64 KiB`, `MAX_META_BYTES = 64 KiB`, strict running-status clearing on SysEx (`0xF0`/`0xF7`) and Meta (`0xFF`) events, and pre-allocation chunk-length verification.
- **MIDI 1.0 & MPE (`midi`, `mpe`)**: Non-overlapping Lower/Upper MPE Zone configuration (`MpeConfiguration`), RPN `0x0006`/`0x0000` handling (`MpeProcessor`), per-note 14-bit pitch-bend, CC74 slide, channel pressure, exact integer `mpe_pitch_bend_cents_x1000`, and finite-checked microtonal `encode_meend_glide` helpers.
- **Exact Tempo Map (`tempo`)**: `TempoMap` supporting up to `MAX_TEMPO_CHANGES = 65_536` `SetTempo` entries and drift-free `u64`/`u128` tick <-> microsecond <-> sample conversions (`ticks_to_samples_checked`, `ticks_to_micros_checked`, `micros_to_ticks_checked`, `samples_to_ticks_checked`).

## Assurance & Verification

`midi-core` adopts `VER01` / `VER04h` / `VER15`:
- Pure computation (`required_capabilities.json` declares `[]`, verified by `ca-capability-analyzer` and `effect_certificate.json`).
- Formal specification in `code/specs/midi-core.warrant` (mirrored byte-for-byte at `midi-core.warrant`), bound via `evidence.bindings`, verified by `tests/warrant_evidence.rs` and `warrant_negctl.py` fault-injection gates, and summarized in `assurance_report.json`.
