# coding_adventures_intel4004_encoder (Dart)

Pure Intel 4004 instruction encoder: opcode constants, the
canonical halt loop, capacity constants, and one helper per
opcode family. The Dart lane of the Rust `intel4004-encoder`
crate.

```dart
import 'package:coding_adventures_intel4004_encoder/intel4004_encoder.dart';

// LDM 5 = 0xD5, XCH r3 = 0xB3, HALT_LOOP = [0x40, 0x00].
print(encodeLdm(5).toRadixString(16)); // d5
print(encodeXch(3).toRadixString(16)); // b3
print(haltLoop); // [64, 0]
```

## API

- [encodeLdm]/[encodeLd]/[encodeXch] — single-byte encoders
  (operand masked to 4 bits).
- [encodeJun] — 2-byte jump (address masked to 12 bits).
- [encodeFim]/[encodeSrc] — pair encoders (pair masked to 3
  bits; FIM data masked to 8 bits).
- [encodeWrm]/[encodeRdm]/[encodeWrStatus]/[encodeRdStatus]/
  [encodeDcl] — fixed and indexed RAM opcodes.
- [ldmOpcode]/[ldOpcode]/[xchOpcode]/[junOpcode]/[fimOpcode]/
  [wrmOpcode]/[rdmOpcode]/[wrStatusOpcode]/[rdStatusOpcode]/
  [dclOpcode] — the opcode constants.
- [haltLoop] — the canonical `JUN 0x000` halt.
- [gpRegisterCount]/[ldmMax]/[ldmMinSigned] — capacity
  constants (16, 15, -8).

Porting notes: the reference's `u8`/`u16` parameters become
`int` with explicit masks. All reference-spelled masks are
verbatim; the FIM data mask (`& 0xFF`) enforces the `u8` type
boundary the reference gets from its type system, keeping the
function total on out-of-range Dart ints (documented,
edge-tested). Byte pairs become `List<int>`.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 11 reference
  tests (10 integration + 1 unit) — pinned opcodes, the halt
  loop, capacities, every encoder family, and JUN masking.
- **Edge** (`test/edge_test.dart`): 14 tests — RAM opcode pins,
  full field sweeps, masking periodicity, JUN round-trips,
  FIM/SRC/status sweeps, the large-data boundary, u8 bytes,
  and the crate-docs examples.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — field round-trips, masking
  periodicity, opcode preservation, and determinism.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes feed every
  operand and the model asserts totality, determinism, u8
  bytes, and field round-trips.
- **Differential**: exhaustive — every `u8` input (256, ×6
  single-operand helpers) plus every `u16` JUN address
  (65,536) and a 1,536-case FIM pair/data sweep against the
  Rust reference through twin drivers: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
