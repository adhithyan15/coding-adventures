# coding_adventures_tls13_server_hello_version_selection

A Dart port of the `tls13-server-hello-version-selection` Rust
crate: exact TLS 1.3 ServerHello version and extension-context
binding.

The prior cipher-suite selection evidence is carried through
the next boundary: extension placement and response-offer
binding under a caller-selected policy, then the mandatory
`supported_versions` selection, which must come from a
detached version offer proven to match the exact ClientHello
data and must be exactly TLS 1.3.

```dart
import 'package:coding_adventures_tls13_server_hello_version_selection/tls13_server_hello_version_selection.dart';

final bound = bindServerHelloVersionSelection(
  selection,
  versionOffer,
  extensionPolicy,
);
final version = bound.version;
```

Binding failures throw a payload-free
`ServerHelloVersionSelectionError`.
