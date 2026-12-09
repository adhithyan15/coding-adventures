# coding_adventures_tls13_extension_context_policy

A Dart port of the `tls13_extension_context_policy` Rust crate:
which TLS 1.3 extensions may appear in which handshake
messages (RFC 8446, section 4.2), and whether a server
extension was actually offered by the client.

The policy decides by exact extension-type equality only. It
never reads extension data: entries are looked up by
`Extension.extensionType`, and diagnostics carry no payload
bytes.

```dart
import 'package:coding_adventures_tls13_extension_block/tls13_extension_block.dart';
import 'package:coding_adventures_tls13_extension_context_policy/tls13_extension_context_policy.dart';

final policy = ExtensionContextPolicy(standardTls13ExtensionRules);
final limits = ExtensionBlockLimits(16384, 64);
final offer = decodeExtensionBlock(clientBytes, limits);
policy.validateClientHello(offer);
final flight = decodeExtensionBlock(serverBytes, limits);
policy.validateServerMessage(
  ServerExtensionContext.encryptedExtensions,
  flight,
  offer,
);
```

Rules longer than 64 entries, rules with empty context sets,
and duplicate rule types all fail construction. Unknown
extension types, forbidden message contexts, unsolicited
server extensions, and a pre-shared-key extension that is
not last each fail validation with a payload-free
`ExtensionContextPolicyError`.
