# coding_adventures_write_ahead_log

A Dart port of the `write-ahead-log` Rust crate: a
length-prefixed write-ahead log over files. Each record is a
little-endian u32 length followed by that many bytes; every
append is flushed for durability.

```dart
import 'package:coding_adventures_write_ahead_log/write_ahead_log.dart';

final writer = WalWriter('/tmp/demo.wal');
writer.appendRecord([1, 2, 3]);

final reader = WalReader('/tmp/demo.wal');
final first = reader.readNext();
```

Reads return null at a clean end of file and throw a
`FileSystemException` on a torn record body. All failures
share the `FileSystemException` channel.
