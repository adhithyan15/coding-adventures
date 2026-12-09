# coding_adventures_http1_chunk_data_frame (Dart)

Strict borrowed decoding of one non-terminal HTTP/1 chunk-data
frame: the declared data bytes plus their exact trailing CRLF.
The Dart lane of the Rust `http1-chunk-data-frame` crate.

```dart
import 'dart:typed_data';
import 'package:coding_adventures_http1_chunk_data_frame/http1_chunk_data_frame.dart';

final input = Uint8List.fromList('secret\r\nnext'.codeUnits);
final frame = decodeHttp1ChunkDataFrame(
    input, 6, Http1ChunkDataFrameLimits(1024));
print(frame.remainder); // [110, 101, 120, 116]
```

## API

- [decodeHttp1ChunkDataFrame] — decode one frame: checks run in
  reference order (terminal size, caller limit, length
  overflow, data completeness, then the two terminator bytes).
- [Http1ChunkDataFrame] — the validated frame: borrowed
  [Http1ChunkDataFrame.chunkData] /
  [Http1ChunkDataFrame.encodedFrame] /
  [Http1ChunkDataFrame.remainder] views plus a redacted
  rendering.
- [Http1ChunkDataFrameLimits] — the positive caller-owned
  maximum.
- [Http1ChunkDataFrameError] ([InvalidLimits],
  [TerminalChunkRequiresSeparateParsing], [ChunkTooLarge],
  [EncodedFrameLengthOverflow], [IncompleteChunkData],
  [IncompleteChunkTerminator], [InvalidChunkTerminator]) —
  thrown on failure, mirroring the reference's `Result`.

Porting notes: borrowed slices become `Uint8List` views (never
copies). The overflow check mirrors `checked_add(2)` against
Dart's int64 ceiling. Two `usize` boundaries are adapted and
edge-tested: a non-positive limit throws [InvalidLimits], and a
negative chunk size (which carries no protocol meaning, unlike
zero) throws [ArgumentError]. Diagnostics are byte-exact,
including the redacted frame rendering.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 8 reference
  tests — exact decode, limit validation, terminal/limit/
  overflow ordering, incomplete-vs-invalid splits, and stable
  errors.
- **Edge** (`test/edge_test.dart`): 13 tests — exact message
  text, value semantics, negative-input adaptations,
  check ordering, overflow corners, exact-end input,
  single-byte chunks, borrowed and offset views, byte-exact
  rendering, and LF/CR-only terminators.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — exact frame splitting, outcome
  determinism, terminal-size priority, and redaction.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes split into input
  and declared size and the model asserts
  only-[Http1ChunkDataFrameError] totality, determinism, and
  exact splits.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes, splits, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
