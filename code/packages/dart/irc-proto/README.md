# coding_adventures_irc_proto

Pure IRC message parsing and serialization. Dart lane of `irc-proto`,
ported from [`code/packages/rust/irc-proto`](../../rust/irc-proto).

The reference crate is dependency-free and this port is too: the core
library has zero dependencies.

## Quick start

```dart
import 'dart:convert';
import 'package:coding_adventures_irc_proto/irc_proto.dart';

void main() {
  final msg = parse('NICK alice');
  print(msg.command); // NICK
  print(utf8.decode(serialize(msg))); // NICK alice
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `Message` fields | same names, mutable | `params` copied defensively |
| `ParseError(String)` + `Display` | `ParseError` + `toString` | exact texts, thrown; no equality (the reference derives none) |
| `MAX_PARAMS` | private const | same value (15) |
| `str::trim` emptiness | spelled Rust `White_Space` set | Dart's trim differs on NEL/NBSP |
| `{:?}` in error texts | same escaping via category table | short forms plus `Cc Cf Cs Co Cn Zl Zp Zs≠space` ranges (`_escape_table.dart`) |
| space splitting | `indexOf(' ')` only | tabs never split, like `find(' ')` |
| `to_uppercase` | `toUpperCase` | identical on realistic input |
| `into_bytes` | UTF-8 encode | identical bytes |

## Errors

Malformed lines throw `ParseError` with the exact reference texts.
`serialize` is total (it never throws, even past the param cap).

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
