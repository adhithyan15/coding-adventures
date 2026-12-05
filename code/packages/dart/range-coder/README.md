# coding_adventures_range_coder

VP8 boolean arithmetic range coder. Dart lane of `range-coder`,
ported from [`code/packages/rust/range-coder`](../../rust/range-coder).

The reference crate is dependency-free and this port is too: the core
library has zero dependencies.

## Quick start

```dart
import 'package:coding_adventures_range_coder/range_coder.dart';

void main() {
  final enc = BoolEncoder();
  enc.writeBit(true, 128);
  enc.writeBit(false, 200);
  final dec = BoolDecoder(enc.finish());
  print(dec.readBit(128)); // true
  print(dec.readBit(200)); // false
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `BoolEncoder::new` / `write_bit` / `write_bits` / `finish` | same names | `finish` consumes: no reuse afterwards (documented, unenforced) |
| `BoolDecoder::new` / `read_bit` / `read_bits` / `is_exhausted` | same names | short inputs seed partially, never panic (the docstring's panic claim is stale; the code is total) |
| `u64 bottom` | `int` | provably below 2³³, so exact |
| `u32 value` | `int` masked to 32 bits per shift | release-wrap parity on hostile streams (debug Rust would panic instead) |
| `u8`/`u32` params | validated `int` | `RangeError` outside the domains (`writeBits` n ≤ 255, `readBits` n ≤ 32 per its doc) |
| `VERSION` | `version` | same string |

## Errors

Out-of-domain inputs (`prob` outside a byte, bad `n`/`value`)
throw `RangeError`. Decoding never throws: short streams seed
partially, exhausted reads pad zeros, and over-reading yields
garbage.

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
