# coding_adventures_bounded_json

Bounded RFC 8259 parsing for hostile protocol inputs. Dart lane of
`bounded-json`, ported from
[`code/packages/rust/bounded-json`](../../rust/bounded-json).

The reference crate is dependency-free and this port is too: the core
library has zero dependencies.

## Quick start

```dart
import 'package:coding_adventures_bounded_json/bounded_json.dart';

void main() {
  final value = parse('{"a":[1,2.5,true,null]}');
  print(serialize(value)); // {"a":[1,2.5,true,null]}
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `JsonNumber::{Integer,Float}` | `IntegerNumber` / `FloatNumber` | `int` is int64 like `i64` |
| `JsonValue::{…}` | `ObjectValue`, `ArrayValue`, … | members as `(String, JsonValue)` records, order and duplicates kept |
| `JsonErrorKind` / `JsonError` | same names | `kind`/`offset` getters; exact `toString`; byte offsets into UTF-8 |
| `JsonSerializeError(Kind)` | same names | exact texts |
| `DEFAULT_MAX_DEPTH` | `defaultMaxDepth` | 128 |
| `parse` / `parse_with_depth_limit` | same names | throw `JsonError`, never copying source text |
| `serialize` / `serialize_with_depth_limit` | same names | throw `JsonSerializeError` |
| float rendering | Rust `{}` port | shortest digits, plain notation, forced `.0` |
| string escapes | same table | lowercase `\u00xx`, `/` never escaped |

## Errors

Parse failures throw `JsonError` with a closed kind and byte offset;
messages never include source text. Serialization throws
`JsonSerializeError` on depth violations and non-finite numbers.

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
