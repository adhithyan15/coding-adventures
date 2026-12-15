# coding_adventures_cfbwriter (Dart)

Compound File Binary Format (OLE2/CFB) writer.
The Dart lane of the Rust `cfb-writer` crate: hand it named
streams, get back deterministic version-3 CFB bytes with a FAT,
mini-FAT, directory, and header.

```dart
import 'package:coding_adventures_cfbwriter/cfbwriter.dart';

final bytes = writeCfb([
  ('Workbook', [0x09, 0x08, 0x00, 0x00]),
  ('\u{5}SummaryInformation', 'tiny'.codeUnits),
]);
print(bytes.sublist(0, 8));
```

## API

- [CfbWriter] collects named streams in insertion order via
  [CfbWriter.addStream]; [CfbWriter.finish] serialises them.
- `writeCfb` is the one-shot convenience function.
- Names longer than 31 UTF-16 units are truncated (lossy, mirroring
  the source); stream bytes outside 0–255 throw [RangeError].
