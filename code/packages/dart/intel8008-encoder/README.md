# coding_adventures_intel8008_encoder (Dart)

Pure Intel 8008 instruction encoder: opcodes, capacity constants,
and the `MVI A` / `JMP` / `CAL` helpers. The Dart lane of the Rust
`intel8008-encoder` crate.

```dart
import 'package:coding_adventures_intel8008_encoder/intel8008_encoder.dart';

// MVI A, 42 → [0x3E, 0x2A]
print(encodeMviA(42)); // [62, 42]
print(encodeJmp(0x123)); // [124, 35, 1]
```

## API

- [encodeMviA] — encode `MVI A, n` as `[0x3E, n]` (immediate
  masked to 8 bits).
- [encodeJmp]/[encodeCal] — encode a 14-bit address as 3 bytes:
  opcode, low byte, high 6 bits (address masked to 14 bits).
- [hlt]/[ret]/[mviA]/[jmp]/[cal] — the opcode constants.
- [gpRegisterCount]/[mviMax] — capacity constants (7, 255).

Porting notes: the reference's `u8`/`u16` parameters become
`int` with explicit masks. Address masking is verbatim
(`& 0x3FFF`); the MVI mask (`& 0xFF`) enforces the `u8` type
boundary the reference gets from its type system, keeping the
function total on out-of-range Dart ints (documented,
edge-tested). Byte arrays become `List<int>`.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 9 reference
  tests — pinned opcodes, MVI vectors, JMP/CAL vectors, masking,
  and the group-01 family check.
- **Edge** (`test/edge_test.dart`): 9 tests — full immediate and
  address sweeps, masking periodicity, high-byte top bits, u8
  bytes, JMP/CAL shape sharing, the large-int boundary, and the
  crate-docs example.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — address round-trips, masking
  periodicity, opcode positions, and determinism.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes feed operands and
  the model asserts totality, determinism, u8 bytes, and
  address round-trips.
- **Differential**: exhaustive — every `u8` immediate (256) and
  every `u16` address (65,536, ×2 helpers) against the Rust
  reference through twin drivers: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
