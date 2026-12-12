# midi-core (C)

**Standard MIDI File (SMF Type 0/1/2), MIDI 1.0, MPE & Exact Tempo-Map Core** — self-contained pure ISO C17 (zero `<math.h>` / `-lm`, zero `__int128`).

Faithful C17 implementation matching the [`DAW03`](../../../specs/DAW03-midi-mpe-smf-core.md) specification, [`midi-core.warrant`](midi-core.warrant), and the Rust [`midi-core`](../../rust/midi-core) contract.

## Features

- **Strict 4-Byte VLQ Codec**: `midi_encode_vlq`, `midi_decode_vlq` enforcing the 28-bit SMF domain (`0..=0x0FFF_FFFF`), rejecting >4-byte continuation chains (`MIDI_ERR_VLQ_TOO_LONG`), truncated inputs (`MIDI_ERR_UNEXPECTED_EOF`), and overflow (`MIDI_ERR_VLQ_OVERFLOW`).
- **MIDI 1.0 & MPE Expression Core**: Channel Voice messages, SysEx (`0xF0`/`0xF7`), Meta events (`EndOfTrack`, `SetTempo`, `TimeSignature`, `KeySignature`, `TrackName`, `Other`), non-overlapping MPE Lower/Upper Zone configuration, `RPN 0x0006` MCM and `RPN 0x0000` Pitch Bend Sensitivity tracking in `midi_mpe_processor_t`, exact `int64_t` `midi_mpe_pitch_bend_cents_x1000`, pure IEEE-754 `midi_mpe_note_frequency_hz`, `midi_semitones_to_pitch_bend_14`, and `midi_encode_meend_glide`.
- **Iterative SMF Type 0 / 1 / 2 Parser & Encoder**: `midi_parse_smf` and `midi_encode_smf` enforcing `MIDI_MAX_BYTES = 16 MiB`, `MIDI_MAX_TRACKS = 128`, `MIDI_MAX_EVENTS = 500,000`, `MIDI_MAX_SYSEX_BYTES = 64 KiB`, `MIDI_MAX_META_BYTES = 64 KiB`, running-status clearing on SysEx/Meta, and `EndOfTrack` invariants.
- **Exact Portable 128-bit Tempo Map**: `midi_ticks_to_micros_checked`, `midi_ticks_to_samples_checked`, `midi_micros_to_ticks_checked`, `midi_samples_to_ticks_checked`, `midi_bpm_to_us_per_quarter`, and multi-segment `midi_tempo_map_t` with zero division-by-zero (`CWE-369`) and zero overflow (`CWE-190`).
- **Zero-CVE & Family-1 Hardened**: Pre-flight pointer/enum/bounds validation (`CWE-476`/`CWE-125`), portable 64-bit split 128-bit math, volatile zero-on-free (`volatile unsigned char *`) with idempotent NULL-ing (`CWE-415`/`CWE-416`), and heap-allocated structures well under `-Wframe-larger-than=16384`.

## Building

```sh
sh BUILD
```

On Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\run.ps1
```
