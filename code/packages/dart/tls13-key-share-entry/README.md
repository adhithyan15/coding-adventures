# coding_adventures_tls13_key_share_entry (Dart)

Bounded TLS 1.3 `KeyShareEntry` framing: validate one named
group with its borrowed key-exchange payload, decode exact
entry prefixes, and encode into caller-owned storage. The Dart
lane of the Rust `tls13-key-share-entry` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_tls13_key_share_entry/tls13_key_share_entry.dart';

final limits = KeyShareLimits(32);
final entry = KeyShareEntry(
    0x001d, Uint8List.fromList([1, 2, 3]), limits);
final output = Uint8List(entry.encodedLength);
print(entry.encode(output)); // 7
final (decoded, remainder) =
    KeyShareEntry.decodePrefix(output, limits);
print(decoded == entry); // true
print(remainder.isEmpty); // true
```

## API

- [KeyShareEntry] — one validated value with [group],
  [keyExchange], and [encodedLength]; [decodePrefix] returns
  the entry plus the unconsumed remainder, and [encode]
  writes the complete entry (returning the byte count; short
  outputs fail with [OutputTooSmall] and stay unchanged).
- [KeyShareLimits] — the validated nonzero wire-representable
  ceiling; zero/over-ceiling maxima throw
  [InvalidMaximumKeyExchangeLength], and negatives
  (unrepresentable as the reference `usize`) are rejected the
  same way.
- [KeyShareEntryError] ([InvalidMaximumKeyExchangeLength],
  [EmptyKeyExchange], [KeyExchangeTooLong], [OutputTooSmall],
  [TruncatedHeader], [TruncatedKeyExchange]) — thrown on
  failure, mirroring the reference's `Result`.
- [keyShareEntryHeaderLength], [maxKeyExchangeLength],
  [maxEncodedKeyShareEntryLength] — the wire constants.

Porting notes: the declared length is validated against the
limit before payload availability, exactly like the reference,
so callers never buffer over-policy bytes. Error renderings
are byte-exact with the reference's `Display`, and the value
rendering mirrors its redacted `Debug` (payload length only).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 7 reference
  tests — exact round-trips, unknown/reserved groups, limit
  and payload validation, atomic capacity failures,
  malformed/over-policy decoding, the wire-format maximum,
  and redacted diagnostics.
- **Edge** (`test/edge_test.dart`): 6 tests — exact message
  text, limits/entry/error value semantics, limit edges,
  group edges, truncation boundaries, and view borrows.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — entry round-trips,
  determinism, the decode model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame entry
  prefixes and the model asserts only-[KeyShareEntryError]
  totality, determinism, and exact re-encoding.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes, groups, payloads, splits, re-encoded bytes,
  buffer states, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
