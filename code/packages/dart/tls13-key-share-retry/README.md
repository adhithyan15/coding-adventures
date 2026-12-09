# coding_adventures_tls13_key_share_retry

A Dart port of the `tls13-key-share-retry` Rust crate: exact
TLS 1.3 HelloRetryRequest key-share transition binding.

A retry-selected group must have appeared in the first
`supported_groups` list, must not have appeared in the
first `key_share` list, and must become the only share in
the second ClientHello; the final ServerHello share must
then select from that exact retained replacement offer.

```dart
import 'package:coding_adventures_tls13_key_share_retry/tls13_key_share_retry.dart';

final selected = bindRetrySelectedGroup(data, policy, groups, initial);
final bound = bindRetriedClientKeyShare(selected, retried);
final finalBound = bindRetryServerKeyShare(bound, serverData, policy);
```

Transition failures throw a payload-free `RetryKeyShareError`.
