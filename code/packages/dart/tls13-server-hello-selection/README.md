# coding_adventures_tls13_server_hello_selection

A Dart port of the `tls13-server-hello-selection` Rust crate:
exact TLS 1.3 ServerHello-to-ClientHello selection binding.

A structurally valid ServerHello is not yet an authorized
server selection: its legacy session ID must echo the
client's exact value, its cipher suite must come from the
client's offer, and the detached policy-bearing offer must
match the ClientHello vector completely and in order. Success
retains all three inputs so later composition cannot
substitute different evidence after this check.

```dart
import 'package:coding_adventures_tls13_server_hello_selection/tls13_server_hello_selection.dart';

final bound = bindServerHelloSelection(clientHello, offer, serverHello);
final suite = bound.cipherSuite;
```

Binding failures throw a payload-free
`ServerHelloSelectionError`.
