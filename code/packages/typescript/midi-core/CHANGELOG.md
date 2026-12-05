# Changelog

## 0.1.0

- Initial TypeScript port of DAW03 (`@coding-adventures/midi-core`) matching `code/specs/DAW03-midi-mpe-smf-core.md` and `code/specs/midi-core.warrant`.
- Added `MidiError` hierarchy (`InvalidHeaderError`, `InvalidTrackHeaderError`, `UnexpectedEofError`, `VlqTooLongError`, `VlqOverflowError`, `MissingStatusByteError`, `InvalidStatusByteError`, `InvalidDataByteError`, `LimitExceededError`, `InvalidParameterError`, `ArithmeticOverflowError`, `TrackLengthMismatchError`) with `safeFormatValue` and trusted `Uint8Array` intrinsic validation/defensive copying.
- Added 4-byte VLQ codec (`encodeVlq`, `encodeVlqInto`, `decodeVlq`, `decodeVlqChecked`).
- Added MIDI 1.0 & MPE primitives (`ChannelMessage`, `SysExKind`, `MetaEvent`, `MidiEventKind`, `MidiEvent`, `MpeZoneConfig`, `MpeConfiguration`, `MpeProcessor`, `mpePitchBendCentsX1000`, `mpePitchBendMillicents`, `mpePitchBendSemitones`, `mpeNoteFrequencyHz`, `semitonesToPitchBend14`, `encodeMeendGlide`).
- Added iterative SMF Type 0 / 1 / 2 parser and encoder (`parseSmf`, `encodeSmf`, `MidiFile`, `MidiTrack`, `TimeDivision`, `SmfFormat`, `SmpteFps`).
- Added exact `BigInt` (`u64`/`u128`) `TempoMap` and timing conversion functions (`ticksToMicrosChecked`, `ticksToSamplesChecked`, `microsToTicksChecked`, `samplesToTicksChecked`, `bpmToUsPerQuarter`).
- Added unit tests, VER15 hostile-input tests (`tests/hostile_inputs.test.ts`), and SplitMix64 PBT + fuzz tests (`tests/pbt.test.ts`).
