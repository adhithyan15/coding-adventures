# coding_adventures_irc_framing

Stateful byte-stream-to-line-frame converter for IRC. Dart lane of
`irc-framing`, ported from
[`code/packages/rust/irc-framing`](../../rust/irc-framing).

Feed raw socket bytes with `feed`; drain complete CRLF-stripped lines
with `frames`. The reference crate is dependency-free and this port is
too: the core library has zero dependencies.

## Quick start

```dart
import 'dart:convert';
import 'package:coding_adventures_irc_framing/irc_framing.dart';

void main() {
  final framer = Framer();
  framer.feed(utf8.encode('NICK alice\r\nUSER alice 0 * :Al'));
  framer.feed(utf8.encode('ice Smith\r\n'));
  for (final frame in framer.frames()) {
    print(utf8.decode(frame));
  }
  // NICK alice
  // USER alice 0 * :Alice Smith
}
```

## Reference mapping

| Rust | Dart | Notes |
| --- | --- | --- |
| `Framer::new` | `Framer()` | unnamed constructor |
| `feed(&[u8])` | `feed(Uint8List)` | byte range enforced by the type |
| `frames() -> Vec<Vec<u8>>` | `frames() -> List<Uint8List>` | same drain order and strip rules |
| `reset` / `buffer_size` | `reset` / `bufferSize` | same semantics |
| `MAX_CONTENT_BYTES` / `MAX_PENDING_BYTES` | private consts | same values (510 / 511) |
| SEC-011 flood bound | same | silent discard, same cap arithmetic |

## Errors

The framer is total: feeding and draining never throw. Overlong
lines (content past 510 bytes) and flooded tails are silently
discarded, exactly like the reference.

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
