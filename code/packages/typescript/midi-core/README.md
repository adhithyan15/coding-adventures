# @coding-adventures/midi-core

Pure, deterministic MIDI 1.0, MPE (MIDI Polyphonic Expression), Standard MIDI File (SMF Type 0 / 1 / 2), and exact `BigInt` tempo-map timing primitives (`DAW03`).

## Features

- **Strict 4-Byte VLQ Codec (`src/vlq.ts`)**: `encodeVlq`, `encodeVlqInto`, `decodeVlq`, and `decodeVlqChecked` enforcing the 28-bit SMF domain (`0..=0x0FFF_FFFF`) with `MAX_VLQ_BYTES = 4`.
- **MIDI 1.0 & MPE Expression Core (`src/midi.ts`, `src/mpe.ts`)**: Typed `ChannelMessage`, `SysExKind`, `MetaEvent`, `MidiEvent`, `MpeZoneConfig`, `MpeConfiguration`, `MpeProcessor`, exact integer `mpePitchBendCentsX1000`, and finite-checked helpers (`mpePitchBendSemitones`, `mpeNoteFrequencyHz`, `semitonesToPitchBend14`, `encodeMeendGlide`) for continuous microtonal trajectories (*meend* / *gamaka*).
- **SMF Type 0 / 1 / 2 Parser & Encoder (`src/smf.ts`)**: Iterative, zero-recursion `parseSmf` and `encodeSmf` enforcing `MAX_MIDI_BYTES = 16 MiB`, `MAX_TRACKS = 128`, `MAX_EVENTS = 500_000`, `MAX_SYSEX_BYTES = 64 KiB`, `MAX_META_BYTES = 64 KiB`, strict running-status clearing on SysEx/Meta, and mandatory `EndOfTrack` (`FF 2F 00`).
- **Exact `BigInt` Tempo Map (`src/tempo.ts`)**: `TempoMap` (`MAX_TEMPO_CHANGES = 65_536`, `TempoMap.fromMidiFile` validating upfront) and checked `u64`/`u128` timing conversions (`ticksToMicrosChecked`, `ticksToSamplesChecked`, `microsToTicksChecked`, `samplesToTicksChecked`, `bpmToUsPerQuarter`).
- **VER15 / Zero-CVE Security Hardening**:
  - Zero runtime dependencies (`dependencies: {}`), zero Node APIs in `src/`, zero regexes (**CWE-1333**), zero recursion (**CWE-674**).
  - Trusted `Uint8Array` intrinsic validation & defensive copying against caller mutation, `DataView` rejection, and `ResizableArrayBuffer` shrinking (**CWE-20 / CWE-400**).
  - Prototype-pollution safe (`Object.freeze`, `safeFormatValue`, no dynamic property lookups on plain objects, **CWE-1321**).
  - Pure capabilities: `capabilities: []` verified by `ca-capability-analyzer`.

## Usage

```ts
import {
  ChannelMessage,
  MidiEvent,
  MidiEventKind,
  MidiFile,
  MidiTrack,
  SmfFormat,
  TempoMap,
  TimeDivision,
  encodeSmf,
  parseSmf,
} from "@coding-adventures/midi-core";

const file = new MidiFile(
  SmfFormat.SingleTrack,
  TimeDivision.ticksPerQuarter(480),
  [
    new MidiTrack([
      new MidiEvent(0, MidiEventKind.channel(ChannelMessage.noteOn(0, 60, 100))),
      new MidiEvent(480, MidiEventKind.channel(ChannelMessage.noteOff(0, 60, 0))),
      new MidiEvent(0, MidiEventKind.meta(0x2f, new Uint8Array(0))),
    ]),
  ]
);

const bytes = encodeSmf(file);
const parsed = parseSmf(bytes);
const tempoMap = TempoMap.fromMidiFile(parsed);
const samples = tempoMap.tickToSamples(480n, 48_000); // 24000n
```
