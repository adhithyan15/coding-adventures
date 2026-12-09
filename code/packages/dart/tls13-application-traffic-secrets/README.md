# coding_adventures_tls13_application_traffic_secrets

A Dart port of the `tls13-application-traffic-secrets` Rust crate:
suite-bound fixed-memory TLS 1.3 application traffic-secret
derivation (RFC 8446, section 7.1).

The primitive derives the client and server application
traffic secrets from an existing base-secret schedule and
transcript-hash snapshot into caller-owned zeroed storage,
returning a success-only borrowed view. It checks only the
snapshot algorithm; exact-message ownership (ClientHello
through the authenticated server Finished) and state
sequencing remain caller responsibilities. Storage wiping is
explicit (`dispose`) plus wipe-before-validate; Dart has no
destructors.

```dart
import 'package:coding_adventures_tls13_application_traffic_secrets/tls13_application_traffic_secrets.dart';

final storage = ApplicationTrafficSecretStorage(selectedSuite);
final secrets = deriveApplicationTrafficSecrets(
  baseSecrets,
  snapshot,
  storage,
);
final client = secrets.clientSecret;
```

Bound failures throw a payload-free `ApplicationTrafficSecretError`.
