/// Property tests for `coding_adventures_vos_sched_fp_bitmap`
/// over the in-lane `pbt` package: random walks against a mask
/// model with ghost agreement, and validation bands. Fixed
/// seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
import 'package:coding_adventures_vos_sched_fp_bitmap/vos_sched_fp_bitmap.dart';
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

int? _highest(int mask) {
  for (var t = 7; t >= 0; t--) {
    if (mask & (1 << t) != 0) {
      return t;
    }
  }
  return null;
}

void main() {
  group('properties', () {
    test('random walks match the mask model with ghost agreement', () {
      _check(
        'walk model',
        checkProperty<BigInt>(
          _b(19301),
          PbtOptions(numTests: 200, seed: _b(19301)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) => (_next(state) >> 16) % n;
            final sched = FpBitmap();
            var bitmap = sched.init();
            var mask = 0;
            final ops = 4 + draw(40);
            for (var i = 0; i < ops; i++) {
              final image = Image(mask: mask);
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
                      vosGhostInsertImg(image, id) != Image(mask: mask)) {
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
                      vosGhostRemoveImg(image, id) != Image(mask: mask)) {
                    return false;
                  }
                  bitmap = pNext;
                default:
                  final (pOut, pNext) = sched.dispatch(bitmap);
                  final want = _highest(mask);
                  if (want == null
                      ? pOut != Pick.idle
                      : pOut != Pick.run(want)) {
                    return false;
                  }
                  if (vosGhostDispatchOut(image) != pOut) {
                    return false;
                  }
                  if (want != null) {
                    mask &= ~(1 << want);
                  }
                  if (vosGhostDispatchImg(image) != Image(mask: mask)) {
                    return false;
                  }
                  bitmap = pNext;
              }
              if (bitmap.toString() != 'Bitmap { mask: $mask }') {
                return false;
              }
            }
            return vosGhostAlphaW(Image(mask: mask)) == AbsW(w: mask);
          },
        ),
      );
    });

    test('ghost validation is exactly u8', () {
      _check(
        'ghost band',
        checkProperty<BigInt>(
          _b(19302),
          PbtOptions(numTests: 200, seed: _b(19302)),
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

            return throws(() => Image(mask: v)) == want &&
                throws(() => AbsW(w: v)) == want &&
                throws(() => CfgN(v: v)) == want;
          },
        ),
      );
    });
  });
}
