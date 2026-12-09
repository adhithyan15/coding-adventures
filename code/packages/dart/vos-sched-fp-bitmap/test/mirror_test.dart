/// Behavioral mirrors of the Rust `vos-sched-fp-bitmap` test suite:
/// the eight `#[test]`s in `tests/behaviour.rs` (the last is
/// ghost-gated in the reference; the port ships the evidence
/// face unconditionally).
library;

import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:coding_adventures_vos_sched_fp_bitmap/vos_sched_fp_bitmap.dart';
import 'package:test/test.dart';

FpBitmap _sched() => FpBitmap();

/// The state whose ready set is exactly the bits of [mask].
Bitmap _stateOf(int mask) {
  var s = _sched().init();
  for (var t = 0; t < 8; t++) {
    if (mask >> t & 1 == 1) {
      final (u, next) = _sched().insert(s, t);
      expect(u, Upd.changed);
      s = next;
    }
  }
  return s;
}

/// The mask of a state, read through the image of the same set.
int _alpha(Bitmap s) {
  // A state is equal to the one built from its mask: find that mask.
  for (var m = 0; m <= 255; m++) {
    if (_stateOf(m) == s) {
      return m;
    }
  }
  throw StateError('no mask builds $s');
}

void main() {
  group('mirrors', () {
    test('n is eight', () {
      expect(_sched().n, 8);
    });

    test('init is the empty set', () {
      expect(_sched().init(), _stateOf(0));
      expect(_sched().dispatch(_sched().init()), (Pick.idle, _sched().init()));
    });

    test('insert matches the reference for every state and id', () {
      for (var mask = 0; mask <= 255; mask++) {
        for (var t = 0; t <= 255; t++) {
          final (u, s2) = _sched().insert(_stateOf(mask), t);
          if (t >= 8) {
            expect((u, s2), (Upd.outOfRange, _stateOf(mask)));
          } else if (mask >> t & 1 == 1) {
            expect((u, s2), (Upd.unchanged, _stateOf(mask)));
          } else {
            expect((u, s2), (Upd.changed, _stateOf(mask | 1 << t)));
          }
        }
      }
    });

    test('remove matches the reference for every state and id', () {
      for (var mask = 0; mask <= 255; mask++) {
        for (var t = 0; t <= 255; t++) {
          final (u, s2) = _sched().remove(_stateOf(mask), t);
          if (t >= 8) {
            expect((u, s2), (Upd.outOfRange, _stateOf(mask)));
          } else if (mask >> t & 1 == 0) {
            expect((u, s2), (Upd.unchanged, _stateOf(mask)));
          } else {
            expect((u, s2), (Upd.changed, _stateOf(mask & ~(1 << t))));
          }
        }
      }
    });

    test('dispatch picks the highest ready thread and removes only it', () {
      for (var mask = 0; mask <= 255; mask++) {
        final (p, s2) = _sched().dispatch(_stateOf(mask));
        if (mask == 0) {
          expect((p, s2), (Pick.idle, _stateOf(0)));
        } else {
          // The reference: scan from 7 down, the obvious way.
          var top = 0;
          for (var t = 7; t >= 0; t--) {
            if (mask >> t & 1 == 1) {
              top = t;
              break;
            }
          }
          expect((p, s2), (Pick.run(top), _stateOf(mask & ~(1 << top))));
        }
      }
    });

    test('draining yields the threads in descending priority', () {
      // 0b1011_0101 (Dart has no binary literals).
      var s = _stateOf(0xb5);
      final order = <int>[];
      while (true) {
        final (p, next) = _sched().dispatch(s);
        s = next;
        if (p case PickRun(:final id)) {
          order.add(id);
        } else {
          break;
        }
      }
      expect(order, [7, 5, 4, 2, 0]);
      expect(s, _sched().init());
    });

    test('insert then remove restores the state', () {
      for (var mask = 0; mask <= 255; mask++) {
        for (var t = 0; t < 8; t++) {
          if (mask >> t & 1 == 0) {
            final (_, s1) = _sched().insert(_stateOf(mask), t);
            expect(_sched().remove(s1, t), (Upd.changed, _stateOf(mask)));
          }
        }
      }
    });

    test('the wrappers forward to the production operations', () {
      expect(vosGhostInit(), Image(mask: 0));
      expect(vosGhostCfgN(), CfgN(v: 8));
      for (var mask = 0; mask <= 255; mask++) {
        final img = Image(mask: mask);
        expect(vosGhostAlphaW(img), AbsW(w: mask));
        for (final t in [0, 3, 7, 8, 255]) {
          final (u, s2) = _sched().insert(_stateOf(mask), t);
          expect(vosGhostInsertOut(img, t), u);
          expect(
            vosGhostAlphaW(vosGhostInsertImg(img, t)).w,
            _alpha(s2),
          );
          final (u2, s3) = _sched().remove(_stateOf(mask), t);
          expect(vosGhostRemoveOut(img, t), u2);
          expect(
            vosGhostAlphaW(vosGhostRemoveImg(img, t)).w,
            _alpha(s3),
          );
        }
        final (p, s2) = _sched().dispatch(_stateOf(mask));
        expect(vosGhostDispatchOut(img), p);
        expect(
          vosGhostAlphaW(vosGhostDispatchImg(img)).w,
          _alpha(s2),
        );
      }
    });
  });
}
