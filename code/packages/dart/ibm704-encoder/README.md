# coding_adventures_ibm704_encoder (Dart)

Canonical IBM 704 instruction-word encoder and transport: Type
A/B layouts over 36-bit words, packed five big-endian bytes per
word. The Dart lane of the Rust `ibm704-encoder` crate.

```dart
import 'package:coding_adventures_ibm704_encoder/ibm704_encoder.dart';

// CLA 2 → [0x01, 0x40, 0, 0, 2]; HTR 0 → [0, 0, 0, 0, 0].
print(packWord(encodeCla(2))); // [1, 64, 0, 0, 2]
print(packWord(encodeHtr(0))); // [0, 0, 0, 0, 0]
```

## API

- [encodeTypeB]/[encodeTypeA] — the historical layouts (Type A
  rejects non-conforming prefixes).
- [encodeInstruction]/[encodeHtr]/[encodeHpr]/[encodeCla] —
  convenience Type B builders.
- [packWord]/[unpackWord]/[unpackWords] — the five-byte
  transport (reserved nibble enforced, first failure wins).
- [htr]/[hpr]/[cla] and the geometry constants ([wordBits],
  [wordMask], [addrMask], [opcodeMask], [tagMask], shifts,
  [signBit]) — the manual's numbers (octal spellings kept in
  comments; Dart has no octal literals).
- [htrHaltBytes] — the canonical all-zero halt word.
- [InvalidTypeAPrefix]/[InvalidLength]/[ReservedNibble] —
  thrown on failure, mirroring the reference's `Result`s.

Porting notes: the reference's `u8`/`u16` operands become
`int` with verbatim masks (negative Dart ints mask
two's-complement, matching `as`-cast wrapping). Two
fixed-shape boundaries throw [ArgumentError]: a negative
Type A prefix (the error message renders the rejected byte
in binary, undefined for negatives) and a non-five-byte
[unpackWord] input (the reference's `[u8; 5]` type). Error
renderings are byte-exact, including the `{prefix:#05b}` and
`{byte:02X}` spellings.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 12 reference
  tests — pinned opcodes, word geometry, both layouts,
  masking, prefix rejection, convenience builders, pack/
  unpack, stream validation, and the halt bytes.
- **Edge** (`test/edge_test.dart`): 11 tests — exact message
  text, value semantics, prefix sweeps, negative adaptations,
  field sweeps, pack corners, length validation,
  short-circuiting, empty streams, and the crate-docs
  examples.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — field round-trips, pack
  round-trips, the prefix rule, and determinism.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes feed every
  operand and stream and the model asserts only-lane-error
  totality, determinism, and round-trips.
- **Differential**: exhaustive operands plus 2 × 1,000
  generated streams (two seeds) against the Rust reference
  through twin drivers, comparing words, bytes, outcomes,
  and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
