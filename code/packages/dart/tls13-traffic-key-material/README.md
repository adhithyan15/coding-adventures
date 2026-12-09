# coding_adventures_tls13_traffic_key_material

A Dart port of the `tls13-traffic-key-material` Rust crate:
cipher-suite-bound fixed-memory TLS 1.3 traffic key and static
IV derivation (RFC 8446, section 7.3).

The primitive derives the record-protection key and static IV
from one imported traffic secret with `HKDF-Expand-Label`
(labels `"key"` and `"iv"`, empty context) into caller-owned
zeroed storage, returning a success-only borrowed view. The
selected suite supplies the sole hash, lengths, labels, and
context policy. Storage wiping is explicit (`dispose`) plus
wipe-before-validate; Dart has no destructors.

```dart
import 'package:coding_adventures_tls13_traffic_key_material/tls13_traffic_key_material.dart';

final storage = TrafficKeyMaterialStorage(selectedSuite);
final material = deriveTrafficKeyMaterial(trafficSecret, storage);
final key = material.key;
```

Bound failures throw a payload-free `TrafficKeyMaterialError`.
