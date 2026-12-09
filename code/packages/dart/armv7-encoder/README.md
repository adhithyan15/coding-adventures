# coding_adventures_armv7_encoder (Dart)

Pure ARMv7-A (A32) instruction encoder: encoding base constants,
canonical words, and the `MOV` helpers. The Dart lane of the Rust
`armv7-encoder` crate.

```dart
import 'package:coding_adventures_armv7_encoder/armv7_encoder.dart';

// MOV r0, #42 = 0xE3A0_002A
print(encodeMovImm(0, 42).toRadixString(16)); // e3a0002a
print(bxLr.toRadixString(16)); // e12fff1e
```

## API

- [encodeMovImm] — encode `MOV Rd, #imm8` (register masked to 4
  bits, immediate to 8 bits).
- [encodeMovReg] — encode `MOV Rd, Rm` (both masked to 4 bits).
- [bxLr]/[bkpt] — the canonical `BX LR` / `BKPT #0` words.
- [movImmR0Base]/[movRegBase] — the encoding bases.
- [gpRegisterCount]/[movImmMax] — capacity constants (12, 255).

Porting notes: the reference's `u8` parameters become `int`
with explicit masks. Register masking is verbatim (`& 0x0F`);
the immediate mask (`& 0xFF`) enforces the `u8` type boundary
the reference gets from its type system, keeping the function
total on out-of-range Dart ints (documented, edge-tested).
Results are `u32`-ranged ints.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 8 reference
  tests — pinned constants, canonical encodings, masking, and
  the BX-LR-vs-BKPT family check.
- **Edge** (`test/edge_test.dart`): 9 tests — full field sweeps,
  field isolation, u32 range, masking periodicity, the
  large/negative-int boundary, and the crate-docs example.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — field round-trips, masking
  periodicity, base-bit preservation, and determinism.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes feed operands and
  the model asserts totality, determinism, u32 range, and
  field round-trips.
- **Differential**: exhaustive — every `(rd, imm8)` and
  `(rd, rm)` pair over the full `u8 × u8` input space (131,072
  cases) against the Rust reference through twin drivers:
  zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
