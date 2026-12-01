# midi-core (C++)

**Standard MIDI File (SMF Type 0/1/2), MIDI 1.0, MPE & Exact Tempo-Map Core** — header-only, self-contained pure ISO C++17 (zero `<cmath>` / `-lm`, zero `__int128`) in namespace `ca::midi_core`.

Faithful C++17 implementation matching the [`DAW03`](../../../specs/DAW03-midi-mpe-smf-core.md) specification, [`midi-core.warrant`](midi-core.warrant), and the Rust [`midi-core`](../../rust/midi-core) contract.

## Features

- **Strict 4-Byte VLQ Codec**: `encode_vlq`, `encode_vlq_into`, `decode_vlq`, `decode_vlq_checked` enforcing the 28-bit SMF domain (`0..=0x0FFF_FFFF`) with bounded 4-byte iteration (`CWE-835`).
- **MIDI 1.0 & MPE Expression Core**: `ChannelMessage`, `SysExKind`, `MetaEvent`, `MidiEventKind`, `MidiEvent`, `MpeZoneConfig`, `MpeConfiguration`, `MpeProcessor`, exact `std::int64_t` `mpe_pitch_bend_cents_x1000`, pure IEEE-754 `mpe_note_frequency_hz`, `semitones_to_pitch_bend_14`, and `encode_meend_glide`.
- **Iterative SMF Type 0 / 1 / 2 Parser & Encoder**: `parse_smf` and `encode_smf` enforcing `MAX_MIDI_BYTES = 16 MiB`, `MAX_TRACKS = 128`, `MAX_EVENTS = 500,000`, `MAX_SYSEX_BYTES = 64 KiB`, `MAX_META_BYTES = 64 KiB`, running-status clearing on SysEx/Meta, and `EndOfTrack` invariants.
- **Exact Portable 128-bit Tempo Map**: `ticks_to_micros_checked`, `ticks_to_samples_checked`, `micros_to_ticks_checked`, `samples_to_ticks_checked`, `bpm_to_us_per_quarter`, and multi-segment `TempoMap` with zero division-by-zero (`CWE-369`) and zero overflow (`CWE-190`).
- **Zero-CVE & Family-1 Hardened**: Pre-flight pointer/enum/bounds validation, portable 64-bit split 128-bit arithmetic, volatile zeroing helpers (`zeroize_bytes`), and stack frames well under `-Wframe-larger-than=16384`.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
