# coding_adventures_http1_chunk_size_line (Dart)

Strict bounded HTTP/1 chunk-size-line decoding: one exact
CRLF-terminated hexadecimal size line under caller-owned line
and chunk-size limits. The Dart lane of the Rust
`http1-chunk-size-line` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_http1_chunk_size_line/http1_chunk_size_line.dart';

final line = decodeHttp1ChunkSizeLine(
    Uint8List.fromList('a\r\n0123456789'.codeUnits),
    Http1ChunkSizeLineLimits(32, 4096));
print(line.chunkSize); // 10
print(line.remainder); // [48, 49, 50, 51, 52, 53, 54, 55, 56, 57]
```

## API

- [decodeHttp1ChunkSizeLine] — decode one exact
  CRLF-terminated chunk-size line (empty sizes, extensions,
  invalid digits, platform overflow, and over-limit lines and
  sizes rejected).
- [Http1ChunkSizeLine] — one validated value with [chunkSize],
  the CRLF-inclusive [encodedLine] view, and the [remainder]
  view (both borrow the input, like the reference).
- [Http1ChunkSizeLineLimits] — caller-owned line and chunk-size
  maxima; out-of-range line maxima throw [InvalidLimits], and
  negative chunk maxima (unrepresentable as the reference
  `usize`) throw [ArgumentError].
- [maxHttp1ChunkSizeLineBytes] — the 8 KiB repository ceiling.
- [Http1ChunkSizeLineError] ([InvalidLimits],
  [IncompleteLine], [LineTooLong], [InvalidLineEnding],
  [EmptyChunkSize], [InvalidChunkSize], [ChunkSizeOverflow],
  [ChunkTooLarge], [ChunkExtensionsUnsupported]) — thrown on
  failure, mirroring the reference's `Result`.

Porting notes: hex parsing folds left-to-right over exact
integers with a per-digit 2^64 check, so invalid-digit,
extension, and overflow precedence matches the reference's
checked arithmetic exactly — including sizes above Dart's
`int` ceiling, which compare against the caller limit without
ever being truncated. Error renderings are byte-exact with the
reference's `Display`, and the value rendering mirrors its
redacted `Debug`.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 7 reference
  tests — zero/upper/lower decoding with borrowed remainders,
  limit validation, exact line/chunk enforcement, the
  repository ceiling, incomplete/non-CRLF lines, empty/invalid/
  extension/overflow rejections, and stable non-echoing errors.
- **Edge** (`test/edge_test.dart`): 7 tests — exact message
  text, error/limit value semantics, rendering with borrow
  pinning, check ordering (extension before hex before
  overflow), uint64/int64 boundaries, the zero chunk limit,
  and CR exactly at the line limit.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — hex round-trips, determinism, the
  limit-enforcement model, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame size lines and
  the model asserts only-[Http1ChunkSizeLineError] totality,
  determinism, and in-window acceptance with exact splits.
- **Differential**: 2 × 1,000 generated size lines (two seeds)
  under two limit sets against the Rust reference through twin
  drivers, comparing outcomes, sizes, splits, and renderings:
  zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
