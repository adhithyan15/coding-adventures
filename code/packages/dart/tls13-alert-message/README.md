# coding_adventures_tls13_alert_message (Dart)

Allocation-free TLS 1.3 alert message framing and disposition:
decode exact two-octet alerts with fail-closed dispositions and
encode standard alerts into caller-owned output. The Dart lane
of the Rust `tls13-alert-message` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_tls13_alert_message/tls13_alert_message.dart';

final received = decodeAlertMessage(Uint8List.fromList([1, 0]));
print(received.disposition); // AlertDisposition.closeNotify

final output = Uint8List.fromList(List<int>.filled(4, 0xa5));
final used = encodeAlertMessage(
    AlertLevel.fatal, AlertDescription.decodeError, output);
print(used); // 2
print(output); // [2, 50, 165, 165]
```

## API

- [decodeAlertMessage] — decode exactly one complete alert
  (any length but two fails with [InvalidMessageLength]).
- [encodeAlertMessage] — encode one standard alert, returning
  the byte count (unknown descriptions, non-fatal error
  alerts, and short outputs rejected before any mutation).
- [ReceivedAlert] — one decoded alert with [legacyLevel],
  [recognizedLegacyLevel], [description], and [disposition].
- [AlertDescription] — one exact wire value with the 27
  standard constants, [fromWire], [wireValue], [isStandard],
  and [disposition].
- [AlertLevel] ([warning]/[fatal] with wire values) and
  [AlertDisposition] ([closeNotify]/[userCanceled]/[error]).
- [AlertError] ([AlertErrorKind]: [InvalidMessageLength],
  [UnknownDescriptionForEncoding], [ErrorAlertMustBeFatal],
  [OutputTooSmall]) — thrown on failure, mirroring the
  reference's `Result`.

Porting notes: the standard registry is a constant set, which
is exactly the reference's value list. Error renderings are
byte-exact with the reference's `Display`, and value
renderings mirror its `Debug` forms (redacted description,
nested alert rendering).

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10 reference
  tests — the standard registry, closure/error dispositions
  over every legacy level, fail-closed unknowns, recognized
  levels, exact-length enforcement, encoder round-trips,
  atomic rejections, short outputs, and redacted diagnostics.
- **Edge** (`test/edge_test.dart`): 6 tests — exact message
  text, kind/error/value semantics, exact renderings,
  wire-value edges, the disposition table, and the full
  encoder level matrix.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — decode round-trips,
  determinism, the disposition model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame alerts and
  the model asserts only-[AlertError] totality, determinism,
  and exact re-encoding.
- **Differential**: 2 × 1,000 generated alerts (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes, dispositions, re-encoded bytes, buffer states,
  and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
