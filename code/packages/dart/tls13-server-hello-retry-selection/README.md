# coding_adventures_tls13_server_hello_retry_selection

A Dart port of the `tls13-server-hello-retry-selection` Rust
crate: exact TLS 1.3 HelloRetryRequest-to-ServerHello
selection continuity.

One server proof in isolation is not a retry handshake: the
retry and final selections must describe one continuous
negotiation, with stable randoms, session IDs, offers,
policies, and selections. The same boundary then attaches
the retry key-share transition to the exact extension data
of all four decoded messages.

```dart
import 'package:coding_adventures_tls13_server_hello_retry_selection/tls13_server_hello_retry_selection.dart';

final retry = bindServerHelloRetrySelection(retryProof, finalProof);
final messages = bindRetryKeyShareMessages(
  retry,
  groups,
  groupLimits,
  shareLimits,
);
final finalShare = bindFinalServerKeyShareMessage(messages);
```

Continuity and composition failures throw payload-free
`ServerHelloRetrySelectionError` or
`RetryKeyShareMessageError` values.
