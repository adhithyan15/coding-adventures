# coding_adventures_jsdoc_comment_extractor (Dart)

Scans raw JavaScript source for `/** ... */` JSDoc block
comments, strips markers and per-line `* ` prefixes, and
returns spans plus cleaned interiors. The Dart lane of the Rust
`jsdoc-comment-extractor` crate.

```dart
import 'package:coding_adventures_jsdoc_comment_extractor/jsdoc_comment_extractor.dart';

final comments =
    extractBlockComments('let x = 1; /** @type {number} */');
print(comments[0].inner); // @type {number}
```

## API

- [extractBlockComments] — scan source, return every JSDoc
  comment in order (unterminated openers stop the scan).
- [BlockComment] — the byte [Span], cleaned [BlockComment.inner]
  text, and [BlockComment.anchorByte].
- [cleanInner]/[stripContinuationPrefix] — the interior
  cleaners (public, like their testable reference shape).
- [rustTrim]/[rustTrimStart]/[isRustWhitespace] — Rust
  `White_Space` trimming, spelled explicitly (Dart's own
  trimming differs on U+FEFF and NEL).

Porting notes: scanning runs over UTF-8 bytes with byte
offsets, exactly like the reference; cut points sit next to
ASCII markers so decoding never splits a character. Span
offsets mask to 32 bits, mirroring the reference's `as u32`
casts. Lone surrogates (unrepresentable in the
reference's `&str`) throw [ArgumentError] rather than
silently shifting offsets. v1 limitations are inherited:
no string-literal awareness, no AST anchoring.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 14 reference
  tests — extraction, prefixes, ordering, skips, termination,
  tabs, the string false-positive, anchors, and paragraph
  breaks.
- **Edge** (`test/edge_test.dart`): 13 tests — value semantics,
  whitespace-table corners, the prefix table, byte spans,
  lone surrogates, adjacency/nesting/termination corners,
  CRLF, marker corners, direct cleaner pins, and the trim
  set.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — the whitespace table over
  every scalar, trim-table agreement, span well-formedness,
  and determinism.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build sources
  and the model asserts only-[ArgumentError] totality,
  determinism, and span/marker well-formedness.
- **Differential**: 2 × 1,000 generated sources (two seeds)
  against the Rust reference through twin drivers, comparing
  spans, interiors, and anchors: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
