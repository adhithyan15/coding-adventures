# coding_adventures_ldpformat (Dart)

Versioned binary serialiser for `.ldp` profile artefacts.
The Dart lane of the Rust `ldp-format` crate: deterministic
little-endian read/write of profile files with a deduplicated
string table.

```dart
import 'package:coding_adventures_ldpformat/ldpformat.dart';

final file = LdpFile(
  header: Header(version: (1, 0), language: 'twig', flags: 0),
  modules: [myModule],
);
final bytes = writeLdp(file);
final restored = readLdp(bytes);
print(restored == file);
```

## API

- [LdpFile] / [Header] / [ModuleRecord] / [FunctionRecord] /
  [InstructionRecord] are the in-memory model; [TypeStatus],
  [PromotionState], and [ObservedKind] are the snapshot enums.
- `writeLdp` serialises deterministically (first-occurrence string
  table); `readLdp` parses bytes back. (Named with the `Ldp`
  suffix because bare `read`/`write` would collide everywhere.)
- [LdpReadError] (11 variants) and [LdpWriteError] (5 variants)
  mirror the source, with `toString` mirroring its `Display` text.
- Counters are [int]s; values outside the 63-bit signed range
  throw [RangeError] (fail-loud representability policy).
