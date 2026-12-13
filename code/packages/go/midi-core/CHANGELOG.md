# Changelog

## 0.1.0 — Standalone Go MIDI 1.0, MPE, SMF & Tempo-Map Core

- Implement pure Go 1.26 leaf module (`capabilities: []`) with full API and
  behavioral parity with `code/packages/rust/midi-core` and `DAW03`.
- Add strict 4-byte VLQ codec (`EncodeVLQ`, `EncodeVLQInto`, `DecodeVLQ`,
  `DecodeVLQChecked`).
- Add MIDI 1.0 `ChannelMessage`, `MetaEvent`, `MidiEvent`, MPE zones,
  `MpeProcessor`, exact millicent pitch-bend math, and `EncodeMeendGlide`.
- Add iterative, zero-recursion SMF Type 0/1/2 parser and encoder (`ParseSMF`,
  `EncodeSMF`) with upfront `Max*` allocation bounds and strict running status.
- Add exact 128-bit checked integer `TempoMap` and constant-tempo conversions.
- Bundle byte-identical `midi-core.warrant` and full unit, Warrant example/claim,
  hostile-input, SplitMix64 PBT, and concurrent `-race` test suites.
