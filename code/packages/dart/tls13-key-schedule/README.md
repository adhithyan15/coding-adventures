# coding_adventures_tls13_key_schedule

A Dart port of the `tls13-key-schedule` Rust crate:
suite-bound fixed-memory TLS 1.3 base-secret schedule
(RFC 8446, section 7.1, no-PSK path).

The schedule derives the Early, Handshake, and Master
secrets from one borrowed ephemeral shared secret into
caller-owned zeroed storage, returning a success-only
borrowed view. Storage wiping is explicit (`dispose`) plus
wipe-before-validate; Dart has no destructors.

```dart
import 'package:coding_adventures_tls13_key_schedule/tls13_key_schedule.dart';

final storage = BaseSecretStorage(selectedSuite);
final secrets = deriveEphemeralBaseSecrets(sharedSecret, storage);
final handshake = secrets.handshakeSecret;
```

Bound failures throw a payload-free `KeyScheduleError`.
