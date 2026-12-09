# coding_adventures_tls13_retry_key_schedule_binding

A Dart port of the `tls13-retry-key-schedule-binding` Rust crate:
exact-message TLS 1.3 retry key-schedule binding.

The package joins a message-bound retry transcript and
message-bound X25519 secret only when they retain the same
exact four-message selection proof, then derives the
repository-owned no-PSK base schedule into caller-owned
storage. Proof and suite substitution fail before derivation
can clear or write that storage.

```dart
import 'package:coding_adventures_tls13_retry_key_schedule_binding/tls13_retry_key_schedule_binding.dart';

final bound = bindRetryKeySchedule(secret, transcript, storage);
final master = bound.baseSecrets.masterSecret;
```

Bound failures throw a redacted `RetryKeyScheduleBindingError`.
