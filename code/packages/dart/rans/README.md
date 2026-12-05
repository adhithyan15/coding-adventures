# coding_adventures_rans

Range Asymmetric Numeral Systems entropy coder. Dart lane of
`rans`, ported from [`code/packages/rust/rans`](../../rust/rans).

The reference crate is dependency-free and this port is too: the core
library has zero dependencies.

## Quick start

```dart
import 'package:coding_adventures_rans/rans.dart';

void main() {
  final table = AnsTable([3, 1]); // A:3/4, B:1/4
  final enc = RansEncoder(table);
  for (final s in [0, 0, 1, 0].reversed) {
    enc.put(s); // push in reverse
  }
  final dec = RansDecoder(table, enc.finish());
  print([dec.get(), dec.get(), dec.get(), dec.get()]); // [0, 0, 1, 0]
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `AnsTable::new` | `AnsTable(counts)` factory | `Result` errors → `FormatException`, exact texts |
| `m` / `log2m` / `alphabet_size` | getters | same values |
| `freq` / `cumfreq` | same names, nullable | `null` out of range (negatives too) |
| stable remainder sort | explicit index tiebreak | Dart's sort is unstable; the tiebreak reproduces the stable order exactly |
| `RansEncoder::put` assert | `RangeError` | exact text; negatives rejected too (`u8` cannot express them) |
| encoder state | `int` | provably below 2²⁵, so exact |
| `finish` (consumes) | `finish()` + no-reuse docs | Dart cannot express moves; reuse is a documented bug, not a new error |
| decoder state | `BigInt` | hostile headers may exceed int64; every op matches u64 arithmetic exactly |
| `RansDecoder::new` | factory | `FormatException` under 8 bytes, exact text |
| `get` padding | same | zeros past the end, never throws |
| counts | `int` validated to u32 | `RangeError` outside (the `u32` type cannot express them) |

## Errors

Table building throws `FormatException` (empty, all-zero, oversized
alphabet, M-cap, zero frequency) and `RangeError` (non-u32 counts).
Encoding throws `RangeError` for out-of-range symbols. Decoding throws
`FormatException` only for short headers; over-reading yields garbage,
never throws.

## Development

```sh
dart pub get
dart format --set-exit-if-changed .
dart analyze --fatal-infos
dart test
dart run coverage:test_with_coverage --branch-coverage \
  --function-coverage --fail-under=95
```

Property tests live in `test/properties_test.dart` (in-lane `pbt`,
fixed seeds); the hostile-input campaign in `test/fuzz_test.dart`
(in-lane `fuzz`, fixed seed). Both are deterministic: same code, same
results, every run.
