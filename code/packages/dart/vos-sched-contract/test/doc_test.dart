/// Documentation tests for
/// `coding_adventures_vos_sched_contract`: the README snippet,
/// exactly as written.
library;

import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:test/test.dart';

class Bitmap implements Sched<int> {
  @override
  int get n => 8;
  @override
  int init() => 0;
  @override
  (Upd, int) insert(int s, int t) {
    if (t >= n) {
      return (Upd.outOfRange, s);
    }
    final bit = 1 << t;
    if (s & bit != 0) {
      return (Upd.unchanged, s);
    }
    return (Upd.changed, s | bit);
  }

  @override
  (Upd, int) remove(int s, int t) {
    if (t >= n) {
      return (Upd.outOfRange, s);
    }
    final bit = 1 << t;
    if (s & bit == 0) {
      return (Upd.unchanged, s);
    }
    return (Upd.changed, s & ~bit);
  }

  @override
  (Pick, int) dispatch(int s) {
    if (s == 0) {
      return (Pick.idle, s);
    }
    final top = 7 - (8 - s.bitLength);
    return (Pick.run(top), s & ~(1 << top));
  }
}

void main() {
  group('docs', () {
    test('readme snippet', () {
      final sched = Bitmap();
      final empty = sched.init();
      expect(sched.n, 8);
      expect(empty, 0);
    });
  });
}
