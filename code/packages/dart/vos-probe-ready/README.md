# coding_adventures_vos_probe_ready

A Dart port of the `vos-probe-ready` Rust crate: the fixture
of the VOS-028b capacity probe. A set of thread ids `0..N` is
one machine word with bit `i` set when `i` is ready.

```dart
import 'package:coding_adventures_vos_probe_ready/vos_probe_ready.dart';

final ready = insert8(6, 3);
final top = pick8(ready);
```

`insert8` and `pick8` work on a byte (N = 8); `insert10`
works on a 16-bit word of which only the low ten bits mean
anything (N = 10). Inputs outside their reference widths
throw an `ArgumentError`; in range, an id past `N` changes
nothing and `pick8` answers 255 for the empty set.
