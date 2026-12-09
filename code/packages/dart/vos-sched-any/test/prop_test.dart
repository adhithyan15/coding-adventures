/// Property tests for `coding_adventures_vos_sched_any`
/// over the in-lane `pbt` package: ghost walks against an
/// oracle-aware model, production/ghost agreement at oracle 0,
/// and validation bands. Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_vos_sched_any/vos_sched_any.dart';
import 'package:coding_adventures_vos_sched_contract/vos_sched_contract.dart';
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

void main() {
  group('properties', () {
    test('ghost walks match the oracle model', () {
      _check(
        'oracle model',
        checkProperty<BigInt>(
          _b(19401),
          PbtOptions(numTests: 200, seed: _b(19401)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) => (_next(state) >> 16) % n;
            var image = Image(mask: draw(256), choice: draw(256));
            var mask = image.mask;
            final oracle = image.choice;
            final ops = 4 + draw(40);
            for (var i = 0; i < ops; i++) {
              switch (draw(3)) {
                case 0:
                  final id = draw(10) - 1;
                  final got = vosGhostInsertOut(image, id);
                  final Upd want;
                  if (id < 0 || id >= 8) {
                    want = Upd.outOfRange;
                  } else if (mask & (1 << id) != 0) {
                    want = Upd.unchanged;
                  } else {
                    want = Upd.changed;
                    mask |= 1 << id;
                  }
                  if (got != want) {
                    return false;
                  }
                  image = vosGhostInsertImg(image, id);
                case 1:
                  final id = draw(10) - 1;
                  final got = vosGhostRemoveOut(image, id);
                  final Upd want;
                  if (id < 0 || id >= 8) {
                    want = Upd.outOfRange;
                  } else if (mask & (1 << id) == 0) {
                    want = Upd.unchanged;
                  } else {
                    want = Upd.changed;
                    mask &= ~(1 << id);
                  }
                  if (got != want) {
                    return false;
                  }
                  image = vosGhostRemoveImg(image, id);
                default:
                  final got = vosGhostDispatchOut(image);
                  final Pick want;
                  if (oracle < 8 && mask & (1 << oracle) != 0) {
                    want = Pick.run(oracle);
                    mask &= ~(1 << oracle);
                  } else {
                    want = Pick.idle;
                  }
                  if (got != want) {
                    return false;
                  }
                  image = vosGhostDispatchImg(image);
              }
              if (image != Image(mask: mask, choice: oracle)) {
                return false;
              }
            }
            return vosGhostAlphaW(image) == AbsW(w: mask);
          },
        ),
      );
    });

    test('production agrees with ghost at oracle 0', () {
      _check(
        'production agreement',
        checkProperty<BigInt>(
          _b(19402),
          PbtOptions(numTests: 200, seed: _b(19402)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) => (_next(state) >> 16) % n;
            final sched = AnySched();
            var bitmap = sched.init();
            var mask = 0;
            final ops = 4 + draw(40);
            for (var i = 0; i < ops; i++) {
              final image = Image(mask: mask, choice: 0);
              switch (draw(3)) {
                case 0:
                  final id = draw(10) - 1;
                  final (pOut, pNext) = sched.insert(bitmap, id);
                  if (vosGhostInsertOut(image, id) != pOut) {
                    return false;
                  }
                  if (id >= 0 && id < 8 && mask & (1 << id) == 0) {
                    mask |= 1 << id;
                  }
                  if (vosGhostInsertImg(image, id) !=
                      Image(mask: mask, choice: 0)) {
                    return false;
                  }
                  bitmap = pNext;
                case 1:
                  final id = draw(10) - 1;
                  final (pOut, pNext) = sched.remove(bitmap, id);
                  if (vosGhostRemoveOut(image, id) != pOut) {
                    return false;
                  }
                  if (id >= 0 && id < 8 && mask & (1 << id) != 0) {
                    mask &= ~(1 << id);
                  }
                  if (vosGhostRemoveImg(image, id) !=
                      Image(mask: mask, choice: 0)) {
                    return false;
                  }
                  bitmap = pNext;
                default:
                  final (pOut, pNext) = sched.dispatch(bitmap);
                  if (vosGhostDispatchOut(image) != pOut) {
                    return false;
                  }
                  if (mask & 1 == 1) {
                    mask &= ~1;
                  }
                  if (vosGhostDispatchImg(image) !=
                      Image(mask: mask, choice: 0)) {
                    return false;
                  }
                  bitmap = pNext;
              }
              if (bitmap.toString() != 'State { mask: $mask, choice: 0 }') {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('ghost validation is exactly u8', () {
      _check(
        'ghost band',
        checkProperty<BigInt>(
          _b(19403),
          PbtOptions(numTests: 200, seed: _b(19403)),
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

            return throws(() => Image(mask: v, choice: 0)) == want &&
                throws(() => Image(mask: 0, choice: v)) == want &&
                throws(() => AbsW(w: v)) == want &&
                throws(() => CfgN(v: v)) == want;
          },
        ),
      );
    });
  });
}
