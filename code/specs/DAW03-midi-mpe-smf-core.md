# DAW03 — Standard MIDI File (SMF), MIDI 1.0, MPE & Tempo-Map Core

**Status**: V1 specification (`midi-core` Rust crate).

**Scope**: Pure, deterministic, zero-unsafe, zero-dependency MIDI 1.0, MPE
(MIDI Polyphonic Expression), Standard MIDI File (SMF Type 0 / 1 / 2), and
exact tempo-map timing primitives for the DAW engine and expressive synthesis
(including continuous microtonal *meend* / *gamaka* trajectories):

1. **Strict 4-Byte VLQ Codec (`src/vlq.rs`)** — `encode_vlq`, `encode_vlq_into`,
   `decode_vlq`, and `decode_vlq_checked`, strictly enforcing the 28-bit SMF
   VLQ domain (`0..=0x0FFF_FFFF`), rejecting >4-byte continuation chains
   (`VlqTooLong`), truncated streams (`UnexpectedEof`), and overflow
   (`VlqOverflow`) via an iterative loop bounded to `MAX_VLQ_BYTES = 4`
   (**CWE-835**).
2. **MIDI 1.0 & MPE Expression Core (`src/midi.rs`, `src/mpe.rs`)** — Strongly
   typed Channel Voice messages (`NoteOff`, `NoteOn`, `PolyAftertouch`,
   `ControlChange`, `ProgramChange`, `ChannelPressure`, `PitchBend`), SysEx and
   Meta events, MPE Lower/Upper Zone configuration (non-overlapping member
   channels, RPN `0x0006` MCM and RPN `0x0000` Pitch Bend Sensitivity),
   per-note expressive state tracking (14-bit pitch-bend, CC74 slide/timbre,
   channel pressure), exact integer `mpe_pitch_bend_cents_x1000`, and finite-checked
   float helpers (`mpe_pitch_bend_semitones`, `mpe_note_frequency_hz`,
   `semitones_to_pitch_bend_14`, `encode_meend_glide`).
3. **Standard MIDI File (SMF Type 0 / 1 / 2) Parser & Encoder (`src/smf.rs`)** —
   Iterative, zero-recursion parser and encoder enforcing `MAX_MIDI_BYTES = 16 MiB`,
   `MAX_TRACKS = 128`, `MAX_EVENTS = 500_000`, `MAX_SYSEX_BYTES = 64 KiB`, and
   `MAX_META_BYTES = 64 KiB`. Strictly checks declared chunk lengths against
   remaining slice bounds before allocating (**CWE-400 / CWE-125**), enforces
   MIDI 1.0 / SMF running-status clearing on SysEx (`0xF0`/`0xF7`) and Meta
   (`0xFF`) events, rejects missing initial status bytes and truncated messages,
   and requires `EndOfTrack` (`FF 2F 00`) at the end of each track.
4. **Exact Integer Tempo Map (`src/tempo.rs`)** — `TempoMap` supporting
   `SetTempo` (`FF 51 03`) changes up to `MAX_TEMPO_CHANGES = 65_536`, positive
   PPQN (`1..=32_767`), and exact `u64`/`u128` checked integer conversion
   between ticks, microseconds, and audio samples (`ticks_to_micros_checked`,
   `ticks_to_samples_checked`, `micros_to_ticks_checked`,
   `samples_to_ticks_checked`, and multi-segment `TempoMap` methods) with
   zero division-by-zero (**CWE-369**) and zero overflow (**CWE-190**).
5. **VER01 / VER04h / VER15 Assurance Adoption** — Pure computation (`capabilities: []`
   in `required_capabilities.json`, verified `effect_certificate.json`),
   Warrant v1 formal spec (`code/specs/midi-core.warrant`) bound via
   `evidence.bindings`, generated evidence harness with negative fault-injection
   controls (`warrant_negctl.py`), and checked `assurance_report.json`.

## 1. Relationship to Existing Specs

`DAW03` complements `DAW01` (`daw-envelope-lfo`) and `DAW02` (`daw-mixer`), and
pairs with `MUS00` (`note-frequency`) and `MUS01` (`pcm-audio`) without touching
`code/packages/{rust,python,typescript}/dsp-filters/` (`AF-04a`).

## 2. Hardening & Zero-CVE Guarantees

Every public entry point enforces fail-closed security boundaries:

| Constant | Value | Purpose |
|---|---|---|
| `MAX_MIDI_BYTES` | `16_777_216` (`16 MiB`) | Maximum SMF input/output byte size (**CWE-400**) |
| `MAX_TRACKS` | `128` | Maximum `MTrk` chunks per SMF file (**CWE-400**) |
| `MAX_EVENTS` | `500_000` | Maximum total parsed/encoded events across all tracks (**CWE-400 / CWE-835**) |
| `MAX_SYSEX_BYTES` | `65_536` (`64 KiB`) | Maximum payload per SysEx event (**CWE-400**) |
| `MAX_META_BYTES` | `65_536` (`64 KiB`) | Maximum payload per Meta event (**CWE-400**) |
| `MAX_TEMPO_CHANGES` | `65_536` | Maximum `SetTempo` entries in a `TempoMap` (**CWE-400**) |
| `MAX_VLQ_BYTES` | `4` | Strict 4-byte SMF VLQ bound (**CWE-835**) |
| `MAX_VLQ_VALUE` | `268_435_455` (`0x0FFF_FFFF`) | Maximum 28-bit VLQ value (**CWE-190**) |
| `MIN_PPQN` / `MAX_PPQN` | `1` / `32_767` | Valid positive PPQN timing resolution (**CWE-369**) |
| `MIN_TEMPO_US_PER_QUARTER` / `MAX_TEMPO_US_PER_QUARTER` | `1` / `16_777_215` | Valid 24-bit `SetTempo` range (**CWE-369**) |
| `MIN_SAMPLE_RATE_HZ` / `MAX_SAMPLE_RATE_HZ` | `1` / `384_000` | Valid sample rate range (**CWE-369 / CWE-400**) |
| `MAX_MPE_BEND_RANGE_SEMITONES` | `96` | Upper bound for MPE pitch-bend sensitivity (**CWE-20**) |

- **CWE-20 (Improper Input Validation)**: Rejects malformed `MThd` / `MTrk` headers,
  SMF format > 2, Format 0 with track count != 1, zero PPQN, invalid SMPTE
  frame rates, invalid status/data bytes (`>= 0x80` in data positions),
  missing initial status bytes under running status, overlapping MPE zones,
  out-of-range MIDI channels/values, and non-finite (`NaN`/`±Inf`) floats.
- **CWE-125 (Out-of-Bounds Read)**: Every read checks remaining slice length
  explicitly; truncated headers, tracks, VLQs, SysEx, Meta, and channel
  messages return `MidiError::UnexpectedEof` or `MidiError::TrackLengthMismatch`.
- **CWE-190 (Integer Overflow)**: All tick accumulation, chunk offsets, VLQ
  accumulation, and timing conversions use `checked_add`, `checked_mul`,
  `u128` intermediates, and `u64::try_from` / `usize::try_from`.
- **CWE-369 (Divide-by-Zero)**: Zero PPQN, zero tempo (`us_per_quarter == 0`),
  zero sample rate (`sample_rate_hz == 0`), and non-positive BPM/bend-range
  values are rejected before division.
- **CWE-400 (Resource Exhaustion)**: Chunk lengths are checked against
  `remaining.len()` and `MAX_MIDI_BYTES` / `MAX_SYSEX_BYTES` / `MAX_META_BYTES`
  before any buffer allocation.
- **CWE-674 / CWE-835 (Unbounded Recursion / Infinite Loops)**: Zero recursion
  and zero regular expressions (**CWE-1333**) anywhere in the crate. Every
  parser loop advances the byte cursor strictly monotonically and enforces
  explicit iteration/event caps (`MAX_VLQ_BYTES`, `MAX_TRACKS`, `MAX_EVENTS`).

## 3. Public API Summary

### 3.1 Errors (`src/error.rs`)
- `MidiError`: `InvalidHeader`, `InvalidTrackHeader`, `UnexpectedEof`,
  `VlqTooLong`, `VlqOverflow`, `MissingStatusByte`, `InvalidStatusByte`,
  `InvalidDataByte`, `LimitExceeded`, `InvalidParameter`, `ArithmeticOverflow`,
  `TrackLengthMismatch`.

### 3.2 VLQ Codec (`src/vlq.rs`)
- `VlqDecoded { value: u32, consumed: u8 }`
- `encode_vlq(value: u32) -> Result<Vec<u8>, MidiError>`
- `encode_vlq_into(value: u32, out: &mut Vec<u8>) -> Result<usize, MidiError>`
- `decode_vlq(input: &[u8]) -> Result<(u32, usize), MidiError>`
- `decode_vlq_checked(input: &[u8]) -> Result<VlqDecoded, MidiError>`

### 3.3 MIDI 1.0 & MPE (`src/midi.rs`, `src/mpe.rs`)
- `ChannelMessage`, `SysExKind`, `MetaEvent`, `MidiEventKind`, `MidiEvent`
- `MpeZoneKind`, `MpeZoneConfig`, `MpeConfiguration`, `MpeMemberState`, `MpeProcessor`
- `mpe_pitch_bend_cents_x1000(bend_14: u16, bend_range_semitones: u8) -> Result<i64, MidiError>`
- `mpe_pitch_bend_semitones(bend_14: u16, bend_range_semitones: u8) -> Result<f64, MidiError>`
- `mpe_note_frequency_hz(note: u8, bend_14: u16, bend_range_semitones: u8, a4_hz: f64) -> Result<f64, MidiError>`
- `semitones_to_pitch_bend_14(semitones_offset: f64, bend_range_semitones: u8) -> Result<u16, MidiError>`
- `encode_meend_glide(...) -> Result<Vec<MidiEvent>, MidiError>`

### 3.4 SMF Parser & Encoder (`src/smf.rs`)
- `SmfFormat`: `SingleTrack` (0), `MultiTrackSync` (1), `MultiTrackAsync` (2)
- `SmpteFps`, `TimeDivision`, `MidiTrack`, `MidiFile`
- `parse_smf(bytes: &[u8]) -> Result<MidiFile, MidiError>`
- `encode_smf(file: &MidiFile) -> Result<Vec<u8>, MidiError>`

### 3.5 Tempo Map & Timing (`src/tempo.rs`)
- `TempoChange`, `TempoMap`
- `ticks_to_micros_checked(delta_ticks: u64, ppqn: u16, us_per_quarter: u32) -> Result<u64, MidiError>`
- `ticks_to_samples_checked(delta_ticks: u64, ppqn: u16, us_per_quarter: u32, sample_rate_hz: u32) -> Result<u64, MidiError>`
- `micros_to_ticks_checked(micros: u64, ppqn: u16, us_per_quarter: u32) -> Result<u64, MidiError>`
- `samples_to_ticks_checked(samples: u64, ppqn: u16, us_per_quarter: u32, sample_rate_hz: u32) -> Result<u64, MidiError>`
- `bpm_to_us_per_quarter(bpm: f64) -> Result<u32, MidiError>`
