/// Port of the reference `cdcl-sat` heap suite (3 tests).
library;

import 'package:coding_adventures_cdcl_sat/cdcl_sat.dart';
import 'package:test/test.dart';

void main() {
  test('pops in activity order', () {
    final activity = [3.0, 7.5, 1.0, 0.5, 9.0];
    final h = VarHeap();
    for (var v = 0; v < 5; v++) {
      h.insert(v, activity);
    }
    h.insert(2, activity); // duplicate insert is a no-op
    final order = <int>[];
    while (true) {
      final v = h.popMax(activity);
      if (v == null) break;
      order.add(v);
    }
    expect(order, equals([4, 1, 0, 2, 3]));
    expect(h.isEmpty, isTrue);
    expect(h.popMax(activity), isNull);
  });

  test('increase key moves a variable up', () {
    final activity = [1.0, 2.0, 3.0, 4.0];
    final h = VarHeap();
    for (var v = 0; v < 4; v++) {
      h.insert(v, activity);
    }
    activity[0] = 10.0;
    h.increased(0, activity);
    h.increased(99, activity); // absent variable: ignored
    expect(h.popMax(activity), equals(0));
    expect(h.contains(0), isFalse);
    expect(h.contains(3), isTrue);
    expect(h.popMax(activity), equals(3));
  });

  test('many random operations keep heap order', () {
    // A small deterministic generator so the test needs no crates.
    var state = 0x12345678;
    int next() {
      state ^= state << 13;
      state ^= state >>> 7;
      state ^= state << 17;
      return state;
    }

    // u64 remainder of the (signed-held) bit pattern.
    int below(int n) {
      final s = next();
      if (s >= 0) {
        return s % n;
      }
      final p32 = (1 << 32) % n;
      return ((p32 * p32) % n + s) % n;
    }

    const n = 200;
    final activity = [for (var i = 0; i < n; i++) below(1000).toDouble()];
    final h = VarHeap();
    h.growTo(n);
    for (var v = 0; v < n; v++) {
      h.insert(v, activity);
    }
    for (var i = 0; i < 500; i++) {
      final v = below(n);
      activity[v] += below(50).toDouble();
      h.increased(v, activity);
    }
    var last = double.infinity;
    while (true) {
      final v = h.popMax(activity);
      if (v == null) break;
      expect(activity[v] <= last, isTrue);
      last = activity[v];
    }
  });
}
