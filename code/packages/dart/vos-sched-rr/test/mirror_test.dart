/// Behavioral mirrors of the Rust `vos-sched-rr` test suite:
/// the fourteen `#[test]`s in `tests/behaviour.rs` (the last
/// two are ghost-gated in the reference; the port ships the
/// evidence face unconditionally).
library;

import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:coding_adventures_vos_sched_rr/vos_sched_rr.dart';
import 'package:test/test.dart';

RoundRobin _sched() => RoundRobin();

/// The state whose ready set is `mask` and whose pointer is [ptr].
Rr _stateOf(int mask, int ptr) {
  assert(ptr < 8);
  var s = _sched().init();
  if (ptr != 0) {
    final served = ptr - 1;
    s = _sched().insert(s, served).$2;
    final (p, s2) = _sched().dispatch(s);
    expect(p, Pick.run(served));
    s = s2;
  }
  for (var t = 0; t < 8; t++) {
    if (mask >> t & 1 == 1) {
      s = _sched().insert(s, t).$2;
    }
  }
  return s;
}

/// The reference: the first ready thread scanning from [ptr], and the next state.
(Pick, int, int) _modelDispatch(int mask, int ptr) {
  for (var k = 0; k < 8; k++) {
    final t = (ptr + k) & 7;
    if (mask >> t & 1 == 1) {
      return (Pick.run(t), mask & ~(1 << t), (t + 1) & 7);
    }
  }
  return (Pick.idle, mask, ptr);
}

/// The image of a reachable state, found by comparing with the states of [_stateOf].
Image _imageOf(Rr s) {
  for (var mask = 0; mask <= 255; mask++) {
    for (var ptr = 0; ptr < 8; ptr++) {
      if (_stateOf(mask, ptr) == s) {
        return Image(mask: mask, ptr: ptr);
      }
    }
  }
  throw StateError('unreachable state: $s');
}

void main() {
  group('mirrors', () {
    test('n is eight', () {
      expect(_sched().n, 8);
    });

    test('init is empty and idle', () {
      expect(_sched().init(), _stateOf(0, 0));
      expect(
        _sched().dispatch(_sched().init()),
        (Pick.idle, _sched().init()),
      );
    });

    test('rotation is fair with all ready', () {
      // All eight ready, pointer 0: eight dispatches serve 0..7 in order.
      var s = _stateOf(0xff, 0);
      for (var want = 0; want < 8; want++) {
        final (p, next) = _sched().dispatch(s);
        expect(p, Pick.run(want));
        s = next;
      }
      expect(_sched().dispatch(s).$1, Pick.idle);
      expect(
        s,
        _stateOf(0, 0),
        reason: 'after serving thread 7 the pointer wrapped to 0',
      );
    });

    test('rotation starts at the pointer', () {
      for (var ptr = 0; ptr < 8; ptr++) {
        var s = _stateOf(0xff, ptr);
        for (var k = 0; k < 8; k++) {
          final (p, next) = _sched().dispatch(s);
          expect(p, Pick.run((ptr + k) & 7), reason: 'ptr $ptr, dispatch $k');
          s = next;
        }
      }
    });

    test('a served thread that comes back waits for the others', () {
      // Threads 1, 3, 5 ready; serve 1; thread 1 becomes ready again at once.
      var s = _stateOf(0x2a, 0);
      final order = <int>[];
      for (var i = 0; i < 4; i++) {
        final (p, next) = _sched().dispatch(s);
        if (p case PickRun(:final id)) {
          order.add(id);
        } else {
          fail('idle');
        }
        s = next;
        if (order.length == 1) {
          s = _sched().insert(s, order.single).$2;
        }
      }
      expect(order, [1, 3, 5, 1]);
    });

    test('wraparound picks a thread below the pointer', () {
      // Only thread 1 ready, pointer 6: the scan runs 6, 7, 0, 1.
      final (p, s2) = _sched().dispatch(_stateOf(0x02, 6));
      expect(p, Pick.run(1));
      expect(s2, _stateOf(0, 2));
      // Pointer 7 and only thread 7 ready: picked at once, pointer wraps to 0.
      final (p2, s3) = _sched().dispatch(_stateOf(0x80, 7));
      expect(p2, Pick.run(7));
      expect(s3, _stateOf(0, 0));
    });

    test('dispatch matches the reference for every reachable state', () {
      for (var mask = 0; mask <= 255; mask++) {
        for (var ptr = 0; ptr < 8; ptr++) {
          final (p, s2) = _sched().dispatch(_stateOf(mask, ptr));
          final (wp, wmask, wptr) = _modelDispatch(mask, ptr);
          expect(
            (p, s2),
            (wp, _stateOf(wmask, wptr)),
            reason: 'mask ${mask.toRadixString(2).padLeft(8, '0')} ptr $ptr',
          );
        }
      }
    });

    test('idle leaves the state alone', () {
      for (var ptr = 0; ptr < 8; ptr++) {
        final s = _stateOf(0, ptr);
        expect(_sched().dispatch(s), (Pick.idle, s));
      }
    });

    test('insert matches the reference and never moves the pointer', () {
      for (var mask = 0; mask <= 255; mask++) {
        for (var ptr = 0; ptr < 8; ptr++) {
          for (var t = 0; t <= 255; t++) {
            final (u, s2) = _sched().insert(_stateOf(mask, ptr), t);
            if (t >= 8) {
              expect((u, s2), (Upd.outOfRange, _stateOf(mask, ptr)));
            } else if (mask >> t & 1 == 1) {
              expect((u, s2), (Upd.unchanged, _stateOf(mask, ptr)));
            } else {
              expect((u, s2), (Upd.changed, _stateOf(mask | 1 << t, ptr)));
            }
          }
        }
      }
    });

    test('remove matches the reference and never moves the pointer', () {
      for (var mask = 0; mask <= 255; mask++) {
        for (var ptr = 0; ptr < 8; ptr++) {
          for (var t = 0; t <= 255; t++) {
            final (u, s2) = _sched().remove(_stateOf(mask, ptr), t);
            if (t >= 8) {
              expect((u, s2), (Upd.outOfRange, _stateOf(mask, ptr)));
            } else if (mask >> t & 1 == 0) {
              expect((u, s2), (Upd.unchanged, _stateOf(mask, ptr)));
            } else {
              expect((u, s2), (Upd.changed, _stateOf(mask & ~(1 << t), ptr)));
            }
          }
        }
      }
    });

    test('an insert that reset the pointer would be caught', () {
      final s = _stateOf(0x0a, 2);
      final (_, real) = _sched().insert(s, 5);
      expect(_sched().dispatch(real).$1, Pick.run(3));
      // The mutant: the same insert, but the pointer goes back to 0.
      final (_, kept) = _sched().insert(_stateOf(0x0a, 0), 5);
      expect(
        _sched().dispatch(kept).$1,
        Pick.run(1),
        reason: 'pointer 0 would serve thread 1',
      );
      expect(real, isNot(kept), reason: 'a reset pointer is a different state');
    });

    test('draining empties the set in at most eight dispatches', () {
      for (var mask = 0; mask <= 255; mask++) {
        for (var ptr = 0; ptr < 8; ptr++) {
          var s = _stateOf(mask, ptr);
          var served = 0;
          while (true) {
            final (p, next) = _sched().dispatch(s);
            if (p case PickRun(:final id)) {
              expect(served >> id & 1, 0, reason: 'thread $id served twice');
              served |= 1 << id;
              s = next;
            } else {
              break;
            }
          }
          expect(served, mask);
        }
      }
    });

    test('the wrappers forward to the production operations', () {
      expect(vosGhostInit(), Image(mask: 0, ptr: 0));
      expect(vosGhostCfgN(), CfgN(v: 8));
      for (var mask = 0; mask <= 255; mask++) {
        for (var ptr = 0; ptr < 8; ptr++) {
          final img = Image(mask: mask, ptr: ptr);
          final s = _stateOf(mask, ptr);
          expect(vosGhostAlphaW(img), AbsW(w: mask));
          for (final t in [0, 3, 7, 8, 255]) {
            final (u, s2) = _sched().insert(s, t);
            expect(vosGhostInsertOut(img, t), u);
            expect(_imageOf(s2), vosGhostInsertImg(img, t));
            final (u2, s3) = _sched().remove(s, t);
            expect(vosGhostRemoveOut(img, t), u2);
            expect(_imageOf(s3), vosGhostRemoveImg(img, t));
          }
          final (p, s2) = _sched().dispatch(s);
          expect(vosGhostDispatchOut(img), p);
          expect(_imageOf(s2), vosGhostDispatchImg(img));
        }
      }
    });

    test('a pointer outside the range is reduced not trusted', () {
      for (var ptr = 8; ptr <= 255; ptr++) {
        final img = Image(mask: 0x10, ptr: ptr);
        expect(vosGhostDispatchOut(img), Pick.run(4));
        expect(vosGhostDispatchImg(img), Image(mask: 0, ptr: 5));
        final empty = Image(mask: 0, ptr: ptr);
        expect(vosGhostDispatchOut(empty), Pick.idle);
        expect(vosGhostDispatchImg(empty), empty);
      }
    });
  });
}
