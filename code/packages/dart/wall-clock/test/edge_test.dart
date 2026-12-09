/// Edge tests: value semantics, ordering, fromMicros seams,
/// advancing-clock state, and rendering.
library;

import 'package:coding_adventures_wall_clock/wall_clock.dart';
import 'package:test/test.dart';

void main() {
  test('instant_value_semantics', () {
    expect(Instant.fromSecs(1.5), Instant.fromSecs(1.5));
    expect(Instant.fromSecs(1.5).hashCode, Instant.fromSecs(1.5).hashCode);
    expect(Instant.fromSecs(1.5), isNot(Instant.fromSecs(1.6)));
    expect(Instant.fromSecs(1.5), isNot('an instant'));
    expect(Instant.epoch, Instant.fromSecs(0.0));
  });

  test('instant_ordering', () {
    expect(Instant.fromSecs(1.0).compareTo(Instant.fromSecs(2.0)), lessThan(0));
    expect(Instant.fromSecs(2.0).compareTo(Instant.fromSecs(2.0)), 0);
    expect(
        Instant.fromSecs(3.0).compareTo(Instant.fromSecs(2.0)), greaterThan(0));
    final sorted = [
      Instant.fromSecs(3.0),
      Instant.fromSecs(-1.0),
      Instant.fromSecs(2.0),
    ]..sort();
    expect(sorted, [
      Instant.fromSecs(-1.0),
      Instant.fromSecs(2.0),
      Instant.fromSecs(3.0),
    ]);
  });

  test('signed_zeros_compare_equal', () {
    // Found by the differential: Rust `partial_cmp` treats the
    // signed zeros as equal, while Dart's `compareTo` orders
    // `-0.0` below `+0.0` — so the lane checks `==` first.
    expect(Instant.fromSecs(-0.0).compareTo(Instant.fromSecs(0.0)), 0);
    expect(Instant.fromSecs(0.0).compareTo(Instant.fromSecs(-0.0)), 0);
  });

  test('nan_sorts_last_by_dart_total_order', () {
    // Documented platform adaptation: the reference's `partial_cmp`
    // returns `None` for NaN, but Dart's `Comparable` requires a
    // total order, so NaN sorts after every other value.
    expect(Instant.fromSecs(double.nan).compareTo(Instant.fromSecs(1e308)),
        greaterThan(0));
    expect(Instant.fromSecs(double.nan).compareTo(Instant.fromSecs(double.nan)),
        0);
    // Equality still mirrors `PartialEq`: NaN != NaN.
    expect(Instant.fromSecs(double.nan), isNot(Instant.fromSecs(double.nan)));
  });

  test('from_micros_maps_pre_epoch_to_epoch', () {
    expect(Instant.fromMicros(-1), Instant.epoch);
    expect(Instant.fromMicros(-1000000000000), Instant.epoch);
    expect(Instant.fromMicros(0), Instant.epoch);
    expect(Instant.fromMicros(1500000).secondsSinceEpoch, 1.5);
    expect(Instant.fromMicros(1).secondsSinceEpoch, 1e-6);
  });

  test('advancing_clock_zero_step', () {
    final clock = AdvancingClock(Instant.fromSecs(5.0), 0.0);
    expect(clock.now(), Instant.fromSecs(5.0));
    expect(clock.now(), Instant.fromSecs(5.0));
  });

  test('advancing_clocks_are_independent', () {
    final a = AdvancingClock(Instant.fromSecs(0.0), 1.0);
    final b = AdvancingClock(Instant.fromSecs(0.0), 1.0);
    expect(a.now(), Instant.fromSecs(0.0));
    expect(a.now(), Instant.fromSecs(1.0));
    expect(b.now(), Instant.fromSecs(0.0));
  });

  test('advancing_clock_fractional_steps_accumulate', () {
    final clock = AdvancingClock(Instant.fromSecs(0.0), 0.1);
    for (var i = 0; i < 10; i++) {
      clock.now();
    }
    // 10 × 0.1 by repeated addition (mirrors the reference's
    // accumulation exactly, warts and all — not `0.1 * 10`).
    expect(clock.now().secondsSinceEpoch, closeTo(1.0, 1e-9));
  });

  test('duration_since_is_antisymmetric', () {
    final a = Instant.fromSecs(100.0);
    final b = Instant.fromSecs(30.0);
    expect(a.durationSince(b), 70.0);
    expect(b.durationSince(a), -70.0);
    expect(a.durationSince(a), 0.0);
  });

  test('rendering_matches_reference_debug', () {
    expect(Instant.fromSecs(1.5).toString(),
        'Instant { seconds_since_epoch: 1.5 }');
    expect(Instant.epoch.toString(), 'Instant { seconds_since_epoch: 0.0 }');
    expect(Instant.fromSecs(-1000.0).toString(),
        'Instant { seconds_since_epoch: -1000.0 }');
  });

  test('system_clock_is_monotonic_enough', () {
    // Two back-to-back reads never go backward (microsecond
    // clock; coarse but monotone here).
    const clock = SystemClock();
    final t0 = clock.now().secondsSinceEpoch;
    final t1 = clock.now().secondsSinceEpoch;
    expect(t1, greaterThanOrEqualTo(t0));
  });

  test('doc_comment_examples', () {
    // The FixedClock example from the crate docs.
    final fixed = FixedClock(Instant.fromSecs(1700000000.0));
    expect(fixed.now().secondsSinceEpoch, 1700000000.0);
    // The AdvancingClock example from the crate docs.
    final advancing = AdvancingClock(Instant.epoch, 1.0);
    final t0 = advancing.now();
    final t1 = advancing.now();
    expect(t1.secondsSinceEpoch - t0.secondsSinceEpoch, 1.0);
  });
}
