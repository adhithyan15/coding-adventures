# coding_adventures_http1_chunked_body_budget (Dart)

Cumulative decoded-byte and chunk-count policy for HTTP/1
chunked bodies: per-chunk ceilings are not aggregate ceilings,
so this library tracks both dimensions. The Dart lane of the
Rust `http1-chunked-body-budget` crate.

```dart
import 'package:coding_adventures_http1_chunked_body_budget/http1_chunked_body_budget.dart';

var budget = Http1ChunkedBodyBudget(Http1ChunkedBodyLimits(10, 2));
budget = budget.advance(4).advance(6);
print(budget.remainingDecodedBodyBytes); // 0
```

## API

- [Http1ChunkedBodyBudget] — the cumulative state: [advance]
  accounts one positive chunk (count checked before length
  arithmetic), plus consumed/remaining getters.
- [Http1ChunkedBodyLimits] — the exact caller-owned ceilings
  (zero is meaningful for either).
- [Http1ChunkedBodyBudgetError] ([ZeroSizedDataChunk],
  [TooManyChunks], [DecodedLengthOverflow],
  [DecodedBodyTooLarge]) — thrown on failure, mirroring the
  reference's `Result`.

Porting notes: the reference's move-only budget becomes an
immutable class — [advance] returns the replacement, and
callers must use it. The decoded-length overflow check mirrors
`checked_add` against Dart's int64 ceiling; the chunk-count
`checked_add(1)` is proven dead (2^63 advances to overflow)
and omitted with a proof comment. Negative limits and chunk
sizes (unrepresentable as `usize`) throw [ArgumentError].
Renderings are byte-exact with the derived `Debug` impls.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 8 reference
  tests — exact limits, both boundaries, zero-size, check
  ordering, both rejections, overflow, and stable errors.
- **Edge** (`test/edge_test.dart`): 13 tests — exact message
  text, value semantics, negative-input adaptations, check
  ordering, overflow corners, immutability, byte-exact
  renderings, and remaining-count math.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — exact accounting, count-limit
  boundary, determinism, and rendering stability.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes choose limits and
  size sequences and the model asserts
  only-[Http1ChunkedBodyBudgetError] totality, determinism, and
  exact counters.
- **Differential**: 2 × 1,000 generated sequences (two seeds)
  against the Rust reference through twin drivers, comparing
  outcomes, counters, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
