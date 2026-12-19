# Content-addressable storage (Dart CAS02)

Reusable verified opaque-object store: the second CAS02 implementation
after Python, kept behavior-identical to it. Content addresses are
content hashes; asking for bytes by hash either returns exactly those
bytes or fails typed. Nothing here knows about Kiln, Git, JSON, or any
toolchain — those serialize their own bytes and store them opaquely.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_content_addressable_storage/content_addressable_storage.dart';

Uint8List sha256(Uint8List data) => /* injected provider */;
final algorithm = HashAlgorithm(name: 'sha256', digestSize: 32, hashBytes: sha256);
final cas = VerifiedCAS(MemoryBackend(), algorithm);
final address = cas.put(Uint8List.fromList([104, 105]));
assert(cas.get(address).length == 2);
```

Two deliberate Dart translations of the CAS02 spec: a missing backend
read returns `null` (the way Dart maps spell absence) instead of raising
the spec's missing-key error, and all byte buffers are defensively
copied because `Uint8List` is mutable. Facade errors, addresses, and
verification order match Python exactly.

`FileBackend` (import `src/file_backend.dart` directly, keeping the
package root free of filesystem providers) stores blobs at the shared
`root/algorithm/hex` layout with exclusive-create staging and rename
publication. `openBackend` in `src/backends.dart` selects `file`,
`memory`, or `auto` behind the interface. Cross-language conformance
runs against `code/specs/fixtures/cas-addresses-v1/`.

Deployments must restrict store-root writes to the owner: every residual
check-then-act window in the path-based backend needs directory-write
access to exploit.
