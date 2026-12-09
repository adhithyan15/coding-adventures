## 0.1.0

- Initial Dart lane of the protobuf identity: the wire-format
  codec (`Writer` with varint, bytes, string, message,
  fixed32, and fixed64 fields; `Reader` cursor yielding
  `Field`/`Value`; the `WireType` enum; the 4-variant error
  type with exact display/debug texts), ported rung-for-rung
  with `u64` wrapping, tag truncation, and error precedence.
- Tests mirror the reference suite (8 tests, plus 7
  value/Debug mirrors) and add 30 edge tests, 4 seeded
  property tests, a doc test, and a 600-iteration seeded fuzz
  campaign; 194/194 lines and 110/110 branches covered
  (75/76 funcs: one uncallable implicit enum constructor).
  Twin drivers agree byte-for-byte with the Rust release on
  870 hostile inputs (333 ok, 537 errors across all 4 kinds
  and all 4 bad wire types, 890 fields across all 4 wires).
