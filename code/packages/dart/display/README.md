# coding_adventures_display (Dart)

VGA text-mode framebuffer simulation. The Dart lane of the Rust
`display` crate: a `DisplayDriver` over caller-provided memory
with cursor handling, scrolling, and snapshots.

```dart
import 'package:coding_adventures_display/display.dart';

final config = const DisplayConfig();
final memory = List.filled(
    config.columns * config.rows * bytesPerCell, 0);
final driver = DisplayDriver(config, memory);
driver.puts('Hello World');
final snap = driver.snapshot();
print(snap.lines[0]); // Hello World
```

## API

- [DisplayDriver] owns the cursor and writes through to the
  caller's [memory] list in place (mirroring the source borrow).
- [DisplayConfig], [Cell], [CursorPosition], and
  [DisplaySnapshot] are the model; 16 `color*` constants plus
  [makeAttribute] cover the palette.
- Bytes the source types as `u8` (characters, attributes) are
  [int]s; out-of-range values throw [RangeError] before any
  domain check (fail-loud policy).
