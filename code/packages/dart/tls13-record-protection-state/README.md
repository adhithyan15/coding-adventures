# coding_adventures_tls13_record_protection_state

A Dart port of the `tls13-record-protection-state` Rust crate:
cipher-suite-bound TLS 1.3 traffic key and record nonce state.

One state binds a validated traffic-key view to a monotonic
record nonce sequence drawn from the same selected suite, so
the key, static IV, nonce length, AEAD routing, and record
ceiling cannot be detached from one another. Each successful
reservation consumes its sequence before returning; the state
has no reset or key-update operation. Record ceilings above
2^63 - 1 fail closed (`unsupportedSuiteParameters`); Dart
integers cannot sequence beyond that bound.

```dart
import 'package:coding_adventures_tls13_record_protection_state/tls13_record_protection_state.dart';

final state = RecordProtectionState(material);
final reservation = state.reserveNext();
final nonce = reservation.nonce;
```

Bound failures throw a payload-free `RecordProtectionStateError`.
