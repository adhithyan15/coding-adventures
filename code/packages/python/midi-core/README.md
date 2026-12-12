# coding-adventures-midi-core

Pure Python MIDI 1.0, MPE, Standard MIDI File (SMF Type 0 / 1 / 2), and exact integer tempo-map core (`DAW03`).

## Features

- **Strict 4-Byte VLQ Codec (`midi_core.vlq`)**: `encode_vlq`, `encode_vlq_into`, `decode_vlq`, and `decode_vlq_checked` enforcing the 28-bit domain (`0..=0x0FFF_FFFF`) with bounded iteration (**CWE-835**).
- **MIDI 1.0 & MPE Expression (`midi_core.midi`, `midi_core.mpe`)**: Channel Voice messages, SysEx/Meta events, Lower/Upper MPE zone management, per-note expression (`MpeProcessor`), exact millicent pitch-bend math (`mpe_pitch_bend_cents_x1000`), and *meend* / *gamaka* trajectories (`encode_meend_glide`).
- **SMF Parser & Encoder (`midi_core.smf`)**: Iterative Type 0 / 1 / 2 parser and encoder enforcing `MAX_MIDI_BYTES = 16 MiB`, `MAX_TRACKS = 128`, `MAX_EVENTS = 500_000`, `MAX_SYSEX_BYTES = 64 KiB`, `MAX_META_BYTES = 64 KiB`, strict running-status clearing, and terminating `EndOfTrack` (**CWE-20 / CWE-125 / CWE-400**).
- **Exact Integer Tempo Map (`midi_core.tempo`)**: `TempoMap` and checked tick / microsecond / sample conversions with explicit `u64` / `u128` overflow and divide-by-zero guards (**CWE-190 / CWE-369**).
- **Pure Stdlib & Hardened**: Zero third-party runtime dependencies, zero `re` (**CWE-1333**), zero recursion (**CWE-674**), explicit `bool` rejection, FTZ (`1.0e-30` and `-0.0 -> +0.0`), and zero OS capabilities (`[]`).
