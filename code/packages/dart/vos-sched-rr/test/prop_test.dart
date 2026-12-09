/// Property tests for `coding_adventures_vos_sched_rr` over
/// the in-lane `pbt` package: walks against a scan model with
/// ghost agreement, and validation bands. Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:coding_adventures_vos_sched_rr/vos_sched_rr.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

int _next(List<int> state) {
  state[0] = (state[0] * 1103515245 + 12345) & 0x7fffffff;
  return state[0];
}

/// The obvious scan: first ready thread from [ptr], and the next state.
(Pick, int, int) _modelDispatch(int mask, int ptr) {
  for (var k = 0; k < 8; k++) {
    final t = (ptr + k) & 7;
    if (mask >> t & 1 == 1) {
      return (Pick.run(t), mask & ~(1 << t), (t + 1) & 7);
    }
  }
  return (Pick.idle, mask, ptr);
}

void main() {
  group('properties', () {
    test('walks match the scan model with ghost agreement', () {
      _check(
        'walk model',
        checkProperty<BigInt>(
          _b(19501),
          PbtOptions(numTests: 200, seed: _b(19501)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) => (_next(state) >> 16) % n;
            final sched = RoundRobin();
            var bitmap = sched.init();
            var mask = 0;
            var ptr = 0;
            final ops = 4 + draw(40);
            for (var i = 0; i < ops; i++) {
              final image = Image(mask: mask, ptr: ptr);
              switch (draw(3)) {
                case 0:
                  final id = draw(10) - 1;
                  final (pOut, pNext) = sched.insert(bitmap, id);
                  final Upd want;
                  if (id < 0 || id >= 8) {
                    want = Upd.outOfRange;
                  } else if (mask & (1 << id) != 0) {
                    want = Upd.unchanged;
                  } else {
                    want = Upd.changed;
                    mask |= 1 << id;
                  }
                  if (pOut != want ||
                      vosGhostInsertOut(image, id) != want ||
                      vosGhostInsertImg(image, id) !=
                          Image(mask: mask, ptr: ptr)) {
                    return false;
                  }
                  bitmap = pNext;
                case 1:
                  final id = draw(10) - 1;
                  final (pOut, pNext) = sched.remove(bitmap, id);
                  final Upd want;
                  if (id < 0 || id >= 8) {
                    want = Upd.outOfRange;
                  } else if (mask & (1 << id) == 0) {
                    want = Upd.unchanged;
                  } else {
                    want = Upd.changed;
                    mask &= ~(1 << id);
                  }
                  if (pOut != want ||
                      vosGhostRemoveOut(image, id) != want ||
                      vosGhostRemoveImg(image, id) !=
                          Image(mask: mask, ptr: ptr)) {
                    return false;
                  }
                  bitmap = pNext;
                default:
                  final (pOut, pNext) = sched.dispatch(bitmap);
                  final (want, wantMask, wantPtr) = _modelDispatch(mask, ptr);
                  if (pOut != want ||
                      vosGhostDispatchOut(image) != want ||
                      vosGhostDispatchImg(image) !=
                          Image(mask: wantMask, ptr: wantPtr)) {
                    return false;
                  }
                  mask = wantMask;
                  ptr = wantPtr;
                  bitmap = pNext;
              }
              if (bitmap.toString() != 'Rr { mask: $mask, ptr: $ptr }') {
                return false;
              }
            }
            return vosGhostAlphaW(Image(mask: mask, ptr: ptr)) == AbsW(w: mask);
          },
        ),
      );
    });

    test('ghost validation is exactly u8', () {
      _check(
        'ghost band',
        checkProperty<BigInt>(
          _b(19502),
          PbtOptions(numTests: 200, seed: _b(19502)),
          (rng) => Gen.integer(_b(-300), _b(600)).sample(rng),
          (i) {
            final v = i.toInt();
            final want = v < 0 || v > 255;
            bool throws(Object Function() f) {
              try {
                f();
              } on ArgumentError {
                return true;
              }
              return false;
            }

            return throws(() => Image(mask: v, ptr: 0)) == want &&
                throws(() => Image(mask: 0, ptr: v)) == want &&
                throws(() => AbsW(w: v)) == want &&
                throws(() => CfgN(v: v)) == want;
          },
        ),
      );
    });
  });
}
