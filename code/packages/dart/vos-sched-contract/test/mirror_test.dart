/// Behavioral mirrors of the Rust `vos-sched-contract` test suite:
/// the four `#[test]`s in `tests/trait_usable.rs`, with the
/// Bitmap and Scan doubles transcribed line-for-line. (The
/// doubles live in the reference test file too; they are not
/// part of the port.)
library;

import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:test/test.dart';

/// Highest-priority-first, one byte of state.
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
    } else {
      return (Upd.changed, s | bit);
    }
  }

  @override
  (Upd, int) remove(int s, int t) {
    if (t >= n) {
      return (Upd.outOfRange, s);
    }
    final bit = 1 << t;
    if (s & bit == 0) {
      return (Upd.unchanged, s);
    } else {
      return (Upd.changed, s & ~bit);
    }
  }

  @override
  (Pick, int) dispatch(int s) {
    if (s == 0) {
      return (Pick.idle, s);
    } else {
      // `7 - leading_zeros` on the u8: bitLength counts from bit 0.
      final top = 7 - (8 - s.bitLength);
      return (Pick.run(top), s & ~(1 << top));
    }
  }
}

/// Lowest-priority-first, one cell per thread: the safety tier only.
class Scan implements Sched<List<bool>> {
  @override
  int get n => 8;

  @override
  List<bool> init() => List.filled(8, false);

  @override
  (Upd, List<bool>) insert(List<bool> s, int t) {
    if (t >= s.length) {
      return (Upd.outOfRange, s);
    }
    if (s[t]) {
      return (Upd.unchanged, s);
    }
    final next = List.of(s);
    next[t] = true;
    return (Upd.changed, next);
  }

  @override
  (Upd, List<bool>) remove(List<bool> s, int t) {
    if (t >= s.length) {
      return (Upd.outOfRange, s);
    }
    if (!s[t]) {
      return (Upd.unchanged, s);
    }
    final next = List.of(s);
    next[t] = false;
    return (Upd.changed, next);
  }

  @override
  (Pick, List<bool>) dispatch(List<bool> s) {
    final i = s.indexWhere((ready) => ready);
    if (i == -1) {
      return (Pick.idle, s);
    }
    final next = List.of(s);
    next[i] = false;
    return (Pick.run(i), next);
  }
}

/// The abstract state, as a mask, for each implementation.
abstract interface class Abs<S> {
  Sched<S> get sched;
  int mask(S s);
  S build(int mask);
}

class BitmapAbs implements Abs<int> {
  @override
  Sched<int> get sched => Bitmap();
  @override
  int mask(int s) => s;
  @override
  int build(int mask) => mask;
}

class ScanAbs implements Abs<List<bool>> {
  @override
  Sched<List<bool>> get sched => Scan();
  @override
  int mask(List<bool> s) {
    var m = 0;
    for (var i = 0; i < s.length; i++) {
      if (s[i]) {
        m |= 1 << i;
      }
    }
    return m;
  }

  @override
  List<bool> build(int mask) => List.generate(8, (i) => mask & (1 << i) != 0);
}

/// `safe_dispatch` of VOS10 section 5.1, over masks.
bool safeDispatch(int m, Pick o, int m2) => switch (o) {
      PickIdle() => m2 == m,
      PickRun(:final id) =>
        id < 8 && m & (1 << id) != 0 && m2 == m & ~(1 << id),
    };

/// `policy_dispatch`: the maximum member, `Idle` only for the empty set.
bool policyDispatch(int m, Pick o, int m2) {
  final top = m == 0 ? Pick.idle : Pick.run(7 - (8 - m.bitLength));
  return o == top && safeDispatch(m, o, m2);
}

/// The abstract `insert` and `remove` of the contract block.
(Upd, int) absInsert(int m, int t) {
  if (t >= 8) {
    return (Upd.outOfRange, m);
  } else if (m & (1 << t) != 0) {
    return (Upd.unchanged, m);
  } else {
    return (Upd.changed, m | (1 << t));
  }
}

(Upd, int) absRemove(int m, int t) {
  if (t >= 8) {
    return (Upd.outOfRange, m);
  } else if (m & (1 << t) != 0) {
    return (Upd.changed, m & ~(1 << t));
  } else {
    return (Upd.unchanged, m);
  }
}

/// The safety obligations over every abstract state and every id
/// (65,536 cases).
void checkSafety<S>(Abs<S> impl) {
  final sched = impl.sched;
  expect(sched.n, 8);
  expect(impl.mask(sched.init()), 0);
  for (var mask = 0; mask < 256; mask++) {
    for (var t = 0; t < 256; t++) {
      final (u, s) = sched.insert(impl.build(mask), t);
      expect((u, impl.mask(s)), absInsert(mask, t));
      final (u2, s2) = sched.remove(impl.build(mask), t);
      expect((u2, impl.mask(s2)), absRemove(mask, t));
    }
    final (o, s) = sched.dispatch(impl.build(mask));
    expect(
      safeDispatch(mask, o, impl.mask(s)),
      isTrue,
      reason: 'mask ${mask.toRadixString(2)}',
    );
  }
}

void main() {
  group('mirrors', () {
    test('the bitmap carries safety and policy', () {
      checkSafety<int>(BitmapAbs());
      final bitmap = Bitmap();
      for (var mask = 0; mask < 256; mask++) {
        final (o, s) = bitmap.dispatch(mask);
        expect(
          policyDispatch(mask, o, s),
          isTrue,
          reason: 'mask ${mask.toRadixString(2)}',
        );
      }
    });

    test('the scan carries safety and fails policy on exactly 247 states', () {
      checkSafety<List<bool>>(ScanAbs());
      final scan = ScanAbs();
      final failing = [
        for (var mask = 0; mask < 256; mask++)
          if (!(() {
            final (o, s) = scan.sched.dispatch(scan.build(mask));
            return policyDispatch(mask, o, scan.mask(s));
          })())
            mask,
      ].length;
      expect(failing, 247);
    });

    test('the enums are plain copyable values', () {
      final u = Upd.changed;
      final copy = u;
      expect(u, copy);
      expect(Upd.unchanged, isNot(Upd.outOfRange));
      final p = Pick.run(3);
      expect(p, p);
      expect(Pick.idle, isNot(Pick.run(0)));
      expect('${p.toString()} ${u.toString()}', 'Run(3) Changed');
    });

    test('out of range ids change nothing and dispatch never panics', () {
      final bitmap = Bitmap();
      for (var t = 8; t < 256; t++) {
        expect(bitmap.insert(10, t), (Upd.outOfRange, 10));
        expect(bitmap.remove(10, t), (Upd.outOfRange, 10));
      }
      var s = bitmap.init();
      for (var t = 0; t < 8; t++) {
        s = bitmap.insert(s, t).$2;
      }
      // draining returns every thread once, highest first, then Idle forever
      for (var expectId = 7; expectId >= 0; expectId--) {
        final (o, next) = bitmap.dispatch(s);
        expect(o, Pick.run(expectId));
        s = next;
      }
      expect(bitmap.dispatch(s), (Pick.idle, 0));
    });
  });
}
