# coding_adventures_wall_clock (Dart)

Injectable wall-clock for deterministic datetime/now/today: one
trait-shaped interface, two deterministic implementations, one
system clock, and the `Instant` type they exchange. The Dart lane
of the Rust `wall-clock` crate.

```dart
import 'package:coding_adventures_wall_clock/wall_clock.dart';

double nowSecs(Clock clock) => clock.now().secondsSinceEpoch;

// Tests inject a fixed instant; production wires SystemClock.
print(nowSecs(FixedClock(Instant.fromSecs(1700000000.0)))); // 1700000000.0
```

## API

- [Clock] — the source-of-now interface.
- [Instant] — seconds since the Unix epoch: [Instant.fromSecs]/
  [Instant.fromMicros]/[Instant.epoch], [Instant.addSecs],
  [Instant.durationSince], and total ordering.
- [FixedClock] — pinned at one instant ([FixedClock.epoch] pins
  the epoch).
- [AdvancingClock] — ticks a fixed step per [Clock.now] call.
- [SystemClock] — reads the host clock (the only impure
  member; declares `time:read`).

Porting notes: the `Cell<f64>` interior mutability becomes a
plain mutable field (Dart has no borrow checker to satisfy).
Ordering ports as [Comparable]: equality (including the signed
zeros) is checked first to match `partial_cmp`, with one
documented adaptation — NaN sorts last (Dart total order)
where the reference returns `None`. The pre-epoch fallback
lives behind the testable [Instant.fromMicros] seam. Renderings
agree with Rust's `{:?}` on ordinary values; extreme exponents
and non-finite spellings are a documented boundary.

## Validation

- **Unit** (`test/mirror_test.dart`): mirrors all 8 reference
  tests — arithmetic, pre-epoch instants, fixed/advancing
  clocks, trait-object injection, and a recent system instant.
- **Edge** (`test/edge_test.dart`): 11 tests — value semantics,
  ordering (incl. the NaN adaptation), the micros seam,
  advancing-clock state, antisymmetry, rendering, system
  monotonicity, and the crate-docs examples.
- **Property** (`test/prop_test.dart`): 4 seeded properties over
  the in-lane `pbt` package — arithmetic round-trips,
  arithmetic progressions, ordering consistency, and
  injection constancy.
- **Fuzz** (`test/fuzz_test.dart`): 2,000-iteration campaign over
  the in-lane `fuzz` package; hostile bytes build
  instants/steps/sequences and the model asserts arithmetic
  totality, determinism, and progression shape.
- **Differential**: 2 × 1,000 generated cases (two seeds)
  against the Rust reference through twin drivers, comparing
  arithmetic, progressions, and renderings bit-for-bit
  (`SystemClock` excluded: wall time differs by nature):
  zero mismatches.
- **Coverage**: 100% lines, all branches hit, and all callable
  functions.
