# coding_adventures_tls13_record_nonce (Dart)

Bounded TLS 1.3 record sequence and per-record nonce derivation:
monotonic per-key state with caller-owned static IVs and outputs.
The Dart lane of the Rust `tls13-record-nonce` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_tls13_record_nonce/tls13_record_nonce.dart';

final policy = NoncePolicy(12, 2);
final sequence = RecordNonceSequence(policy);
final staticIv = Uint8List.fromList(List<int>.filled(12, 0xa5));
final nonce = Uint8List(12);

final reservation = sequence.reserveNextNonce(staticIv, nonce);
print(reservation.sequenceNumber); // 0
print(nonce); // [165, 165, ...] (the static IV)
```

## API

- [RecordNonceSequence] — mutable monotonic state with
  [policy], [recordsUsed], and [remainingRecords];
  [reserveNextNonce] consumes the next sequence in place.
- [NoncePolicy] — the validated IV length and record ceiling.
- [ReservedNonce] — evidence of one consumed [sequenceNumber].
- [NonceError] ([InvalidIvLength], [InvalidRecordLimit],
  [StaticIvLengthMismatch], [OutputLengthMismatch],
  [SequenceExhausted]) — thrown on failure, mirroring the
  reference's `Result`.
- [minIvLength] / [maxIvLength] — the 8..255 work bound.

Porting notes: record ceilings above Dart's `int` ceiling are
unrepresentable (the reference accepts through `u64::MAX`);
every behavior at or below the int64 ceiling matches exactly,
and the checked-addition overflow arm is provably dead on both
sides (the exhaustion check runs first). Error renderings are
byte-exact with the reference's `Display`, and value
renderings mirror its `Debug` forms.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 10 reference
  tests — closed policy bounds, first/second nonces, full and
  padded sequence layouts, atomic exhaustion and length
  failures, validation-before-exhaustion ordering, separate
  states, and stable redacted errors.
- **Edge** (`test/edge_test.dart`): 5 tests — exact message
  text, policy/reservation/error value semantics, the
  network-order layout with a 64K carry run, policy edges,
  and state isolation.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — the XOR reservation model,
  determinism, independence, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame policies
  and IVs and the model asserts only-[NonceError] totality
  and determinism.
- **Differential**: 2 × 1,000 generated sessions (two seeds)
  against the Rust reference through twin drivers, comparing
  policies, every reserved nonce, counters, and renderings:
  zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
