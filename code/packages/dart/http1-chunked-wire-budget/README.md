# coding_adventures_http1_chunked_wire_budget (Dart)

Cumulative encoded-input policy for a future HTTP/1 chunked
decoder: tracks the complete transfer-coding wire length
without seeing bytes. The Dart lane of the Rust
`http1-chunked-wire-budget` crate.

```dart
import 'package:coding_adventures_http1_chunked_wire_budget/http1_chunked_wire_budget.dart';

final budget = Http1ChunkedWireBudget(Http1ChunkedWireLimit(12))
    .advance(5)
    .advance(7);
print(budget.accountedWireBytes); // 12
print(budget.remainingWireBytes); // 0
```

## API

- [Http1ChunkedWireLimit] — the caller-owned exact ceiling
  ([maximumWireBytes]); zero is meaningful, negatives
  (unrepresentable as the reference `usize`) throw
  [ArgumentError].
- [Http1ChunkedWireBudget] — immutable consumed-and-replaced
  cumulative state with [limit], [accountedWireBytes], and
  [remainingWireBytes]; [advance] returns the replacement
  (callers must use it, like the reference's move).
- [Http1ChunkedWireBudgetError] ([ZeroLengthAdvance],
  [WireLengthOverflow], [WireBudgetExceeded]) — thrown on
  failure, mirroring the reference's `Result`.

Porting notes: the reference's `checked_add` overflow arm is
provably unreachable in the port (both summands are Dart
`int`s, so their sum is at most 2^64 - 2) and is removed with
a proof comment; the subtraction-form limit check matches the
reference exactly, and [WireLengthOverflow] survives as a type
with exact rendering tests. Error renderings are byte-exact
with the reference's `Display`, and value renderings mirror
its derived `Debug`.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 7 reference
  tests — exact initial state, segmented advances to the
  boundary, the zero limit, zero-length rejection,
  over-limit rejection, the platform-length boundary (at the
  int64 ceiling, where the reference also reports the budget
  error), and stable errors.
- **Edge** (`test/edge_test.dart`): 5 tests — exact message
  text, limit/budget/error value semantics, negative inputs,
  int64 ceiling edges, and replacement semantics.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — the sequential fold model,
  conservation, determinism, and fixed renderings.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes frame limits and
  segments and the model asserts
  only-[Http1ChunkedWireBudgetError] totality, determinism,
  and conservation.
- **Differential**: 2 × 1,000 generated folds (two seeds, plus
  fixed boundary cases) against the Rust reference through
  twin drivers over the representable int64 domain, comparing
  outcomes, states, and renderings: zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
