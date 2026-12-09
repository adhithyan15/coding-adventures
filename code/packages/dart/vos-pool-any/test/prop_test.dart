/// Property tests for `coding_adventures_vos_pool_any` over
/// the in-lane `pbt` package: ghost walks against an
/// oracle-aware model, production/ghost agreement at oracle 0,
/// and validation bands. Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_vos_pool_any/vos_pool_any.dart';
import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';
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

int? _lowest(int mask) {
  for (var id = 0; id < 8; id++) {
    if (mask & (1 << id) != 0) {
      return id;
    }
  }
  return null;
}

void main() {
  group('properties', () {
    test('ghost walks match the oracle model', () {
      _check(
        'oracle model',
        checkProperty<BigInt>(
          _b(19201),
          PbtOptions(numTests: 200, seed: _b(19201)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) => (_next(state) >> 16) % n;
            var image = Image(mask: 0xff, lastchoice: draw(256));
            var mask = 0xff;
            final oracle = image.lastchoice;
            final ops = 4 + draw(40);
            for (var i = 0; i < ops; i++) {
              if (draw(2) == 0) {
                final out = vosGhostAllocOut(image);
                final int? want;
                if (mask == 0) {
                  want = null;
                } else if (oracle < 8 && mask & (1 << oracle) != 0) {
                  want = oracle;
                } else {
                  want = _lowest(mask);
                }
                if (want == null ? out != Alloc.empty : out != Alloc.id(want)) {
                  return false;
                }
                if (want != null) {
                  mask &= ~(1 << want);
                }
                image = vosGhostAllocImg(image);
              } else {
                final id = draw(10) - 1;
                final out = vosGhostFreeOut(image, id);
                final Free want;
                if (id < 0 || id >= 8) {
                  want = Free.outOfRange;
                } else if (mask & (1 << id) != 0) {
                  want = Free.unchanged;
                } else {
                  want = Free.freed;
                  mask |= 1 << id;
                }
                if (out != want) {
                  return false;
                }
                image = vosGhostFreeImg(image, id);
              }
              if (image != Image(mask: mask, lastchoice: oracle)) {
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
          _b(19202),
          PbtOptions(numTests: 200, seed: _b(19202)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) => (_next(state) >> 16) % n;
            final pool = AnyPool();
            var bitmap = pool.init();
            var mask = 0xff;
            final ops = 4 + draw(40);
            for (var i = 0; i < ops; i++) {
              final image = Image(mask: mask, lastchoice: 0);
              if (draw(2) == 0) {
                final (pOut, pNext) = pool.alloc(bitmap);
                if (vosGhostAllocOut(image) != pOut) {
                  return false;
                }
                final gNext = vosGhostAllocImg(image);
                if (pNext.toString() !=
                    'State { mask: ${gNext.mask}, lastchoice: 0 }') {
                  return false;
                }
                final want = _lowest(mask);
                if (want != null) {
                  mask &= ~(1 << want);
                }
                bitmap = pNext;
              } else {
                final id = draw(10) - 1;
                final (pOut, pNext) = pool.free(bitmap, id);
                if (vosGhostFreeOut(image, id) != pOut) {
                  return false;
                }
                if (id >= 0 && id < 8 && mask & (1 << id) == 0) {
                  mask |= 1 << id;
                }
                bitmap = pNext;
              }
              if (bitmap.toString() != 'State { mask: $mask, lastchoice: 0 }') {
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
          _b(19203),
          PbtOptions(numTests: 200, seed: _b(19203)),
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

            return throws(() => Image(mask: v, lastchoice: 0)) == want &&
                throws(() => Image(mask: 0, lastchoice: v)) == want &&
                throws(() => AbsW(w: v)) == want &&
                throws(() => CfgB(v: v)) == want;
          },
        ),
      );
    });
  });
}
