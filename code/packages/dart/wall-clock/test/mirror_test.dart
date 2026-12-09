/// Mirror tests for `coding_adventures_wall_clock`: the
/// reference `wall-clock/src/lib.rs` unit tests, ported 1:1.
library;

import 'package:coding_adventures_wall_clock/wall_clock.dart';
import 'package:test/test.dart';

void main() {
  test('instant_arithmetic_round_trips', () {
    final a = Instant.fromSecs(100.0);
    final b = a.addSecs(50.5);
    expect(b.secondsSinceEpoch, 150.5);
    expect(b.durationSince(a), 50.5);
  });

  test('instant_can_predate_epoch', () {
    final pre = Instant.fromSecs(-1000.0);
    expect(pre.secondsSinceEpoch < Instant.epoch.secondsSinceEpoch, isTrue);
  });

  test('fixed_clock_returns_same_instant_each_call', () {
    final target = Instant.fromSecs(42.0);
    final clock = FixedClock(target);
    for (var i = 0; i < 10; i++) {
      expect(clock.now(), target);
    }
  });

  test('fixed_clock_epoch_helper', () {
    const clock = FixedClock.epoch();
    expect(clock.now(), Instant.epoch);
  });

  test('advancing_clock_steps_forward', () {
    final clock = AdvancingClock(Instant.fromSecs(0.0), 1.0);
    final t0 = clock.now();
    final t1 = clock.now();
    final t2 = clock.now();
    expect(t0.secondsSinceEpoch, 0.0);
    expect(t1.secondsSinceEpoch, 1.0);
    expect(t2.secondsSinceEpoch, 2.0);
  });

  test('advancing_clock_supports_negative_step', () {
    final clock = AdvancingClock(Instant.fromSecs(100.0), -5.0);
    final t0 = clock.now();
    final t1 = clock.now();
    expect(t0.secondsSinceEpoch, 100.0);
    expect(t1.secondsSinceEpoch, 95.0);
  });

  test('clock_trait_object_works_for_injection', () {
    // The "real" use case: a function that depends on a clock.
    double nowSecs(Clock clock) => clock.now().secondsSinceEpoch;

    final fixed = FixedClock(Instant.fromSecs(7.0));
    expect(nowSecs(fixed), 7.0);

    final advancing = AdvancingClock(Instant.fromSecs(10.0), 1.0);
    expect(nowSecs(advancing), 10.0);
    expect(nowSecs(advancing), 11.0);
  });

  test('system_clock_returns_a_recent_instant', () {
    const clock = SystemClock();
    final t = clock.now();
    // Test relative to a "definitely in the past" anchor — Jan 1 2020.
    const jan12020 = 1577836800.0;
    expect(t.secondsSinceEpoch > jan12020, isTrue);
  });
}
