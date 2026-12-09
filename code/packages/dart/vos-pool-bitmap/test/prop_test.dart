/// Property tests for `coding_adventures_vos_pool_bitmap`
/// over the in-lane `pbt` package: random walks against a
/// bitmask model, ghost/production agreement, and validation
/// bands. Fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_vos_pool_bitmap/vos_pool_bitmap.dart';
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
    test('random walks match the mask model', () {
      _check(
        'walk model',
        checkProperty<BigInt>(
          _b(19101),
          PbtOptions(numTests: 200, seed: _b(19101)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) => (_next(state) >> 16) % n;
            final pool = BitmapPool();
            var bitmap = pool.init();
            var mask = 0xff;
            final ops = 4 + draw(40);
            for (var i = 0; i < ops; i++) {
              if (draw(2) == 0) {
                final (result, next) = pool.alloc(bitmap);
                final want = _lowest(mask);
                if (want == null
                    ? result != Alloc.empty
                    : result != Alloc.id(want)) {
                  return false;
                }
                if (want != null) {
                  mask &= ~(1 << want);
                }
                bitmap = next;
              } else {
                final id = draw(10) - 1;
                final (result, next) = pool.free(bitmap, id);
                final Free want;
                if (id < 0 || id >= 8) {
                  want = Free.outOfRange;
                } else if (mask & (1 << id) != 0) {
                  want = Free.unchanged;
                } else {
                  want = Free.freed;
                  mask |= 1 << id;
                }
                if (result != want) {
                  return false;
                }
                bitmap = next;
              }
              // Debug shape tracks the model mask.
              if (bitmap.toString() != 'Bitmap { free_mask: $mask }') {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });

    test('ghost forwards production on every mask', () {
      _check(
        'ghost agreement',
        checkProperty<BigInt>(
          _b(19102),
          PbtOptions(numTests: 200, seed: _b(19102)),
          (rng) => Gen.integer(_b(0), _b(9999)).sample(rng),
          (seed) {
            final state = [seed.toInt() + 1];
            int draw(int n) => (_next(state) >> 16) % n;
            final pool = BitmapPool();
            // Reach an arbitrary mask through the interface.
            var bitmap = pool.init();
            for (var i = 0; i < 8; i++) {
              bitmap = pool.alloc(bitmap).$2;
            }
            var mask = 0;
            for (var id = 0; id < 8; id++) {
              if (draw(2) == 0) {
                bitmap = pool.free(bitmap, id).$2;
                mask |= 1 << id;
              }
            }
            final image = Image(freeMask: mask);
            // alloc projections agree with production.
            final (allocOut, allocNext) = pool.alloc(bitmap);
            if (vosGhostAllocOut(image) != allocOut) {
              return false;
            }
            final lowest = _lowest(mask);
            final allocMask = lowest == null ? mask : mask & ~(1 << lowest);
            if (vosGhostAllocImg(image).freeMask != allocMask) {
              return false;
            }
            if (allocNext.toString() != 'Bitmap { free_mask: $allocMask }') {
              return false;
            }
            // free projections agree for sampled ids.
            for (var k = 0; k < 4; k++) {
              final id = draw(10) - 1;
              final (freeOut, freeNext) = pool.free(bitmap, id);
              if (vosGhostFreeOut(image, id) != freeOut) {
                return false;
              }
              final freeMask = (id < 0 || id >= 8 || mask & (1 << id) != 0)
                  ? mask
                  : mask | (1 << id);
              if (vosGhostFreeImg(image, id).freeMask != freeMask) {
                return false;
              }
              if (freeNext.toString() != 'Bitmap { free_mask: $freeMask }') {
                return false;
              }
            }
            return vosGhostAlphaW(image) == AbsW(w: mask) &&
                vosGhostInit() == Image(freeMask: 0xff) &&
                vosGhostCfgB() == CfgB(v: 8);
          },
        ),
      );
    });

    test('ghost validation is exactly u8', () {
      _check(
        'ghost band',
        checkProperty<BigInt>(
          _b(19103),
          PbtOptions(numTests: 200, seed: _b(19103)),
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

            return throws(() => Image(freeMask: v)) == want &&
                throws(() => AbsW(w: v)) == want &&
                throws(() => CfgB(v: v)) == want;
          },
        ),
      );
    });
  });
}
