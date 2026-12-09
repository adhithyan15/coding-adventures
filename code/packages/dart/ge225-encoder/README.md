# coding_adventures_ge225_encoder (Dart)

Pure GE-225 instruction encoder: the encoding tables
(opcode constants and `encode_*` helpers) and nothing
else. Each 20-bit instruction word is emitted as 3 bytes,
big-endian, with the top 4 bits of byte 0 always zero.
The Dart lane of the Rust `ge225-encoder` crate.

```dart
// LDA 5 = [0x01, 0x00, 0x05]
assert(encodeLda(5).toList() == [0x01, 0x00, 0x05]);
```

## API

- [encodeLda]/[encodeSta]/[encodeLd]/[encodeAdd]/
  [encodeSub]/[encodeBr]/[encodeBnz]/[encodeBz]/
  [encodeBmi]/[encodeJsr] — the ten 3-byte encoders.
- [decodeWord] — decode a 3-byte word into its opcode
  nibble and low 16 payload bits (strips byte 0's top
  nibble).
- [haltWord]/[rtsWord] — the canonical words (fresh
  copies per access).
- [ldaOpcodeNibble]…[bmiOpcodeNibble] — the 11 opcode
  nibbles.
- [gpRegisterCount]/[ldaMaxSigned]/[ldaMinSigned]/
  [ldaMaxUnsigned] — the capacity constants.

Porting notes: the reference `u16` immediates and
addresses become range-checked `int` parameters
(out-of-range inputs throw [ArgumentError], since the
reference types cannot express them); the register
`& 0x0F` mask extends to every integer (the unique
bitwise-consistent total extension, pinned for negatives
and huge magnitudes); words of any length but 3 throw
[ArgumentError] at decode; the `[u8; 3]` word constants
become getters returning fresh copies, matching the
reference value semantics.
