/// Edge-case, contract, and boundary tests for `vos-pool-bitmap`.
library;

import 'package:coding_adventures_vos_pool_bitmap/vos_pool_bitmap.dart';
import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';
import 'package:test/test.dart';

BitmapPool _pool() => BitmapPool();

void main() {
  group('debug spellings', () {
    test('Bitmap debug is pinned bytewise', () {
      expect(_pool().init().toString(), 'Bitmap { free_mask: 255 }');
      final (_, s1) = _pool().alloc(_pool().init());
      expect(s1.toString(), 'Bitmap { free_mask: 254 }');
      var s = _pool().init();
      for (var i = 0; i < 8; i++) {
        s = _pool().alloc(s).$2;
      }
      expect(s.toString(), 'Bitmap { free_mask: 0 }');
    });

    test('ghost debug is pinned bytewise', () {
      expect(
        Image(freeMask: 0).toString(),
        'Image { free_mask: 0 }',
      );
      expect(AbsW(w: 7).toString(), 'AbsW { w: 7 }');
      expect(CfgB(v: 8).toString(), 'CfgB { v: 8 }');
    });

    test('ghost entry points render', () {
      expect(vosGhostInit().toString(), 'Image { free_mask: 255 }');
      expect(vosGhostCfgB().toString(), 'CfgB { v: 8 }');
      expect(
        vosGhostAlphaW(Image(freeMask: 19)).toString(),
        'AbsW { w: 19 }',
      );
    });
  });

  group('state equality', () {
    test('same mask via different paths is equal', () {
      // 0xfc via two allocs…
      final (r1, a) = _pool().alloc(_pool().init());
      final (r2, b) = _pool().alloc(a);
      expect((r1, r2), (Alloc.id(0), Alloc.id(1)));
      // …vs alloc three, free the middle id back.
      final (_, c) = _pool().alloc(b);
      final (f, d) = _pool().free(c, 2);
      expect(f, Free.freed);
      expect(d, b);
      expect(d.hashCode, b.hashCode);
    });

    test('different masks are unequal', () {
      final init = _pool().init();
      final (_, one) = _pool().alloc(init);
      expect(one, isNot(init));
      expect(init == 'bitmap', isFalse);
    });
  });

  group('ghost validation', () {
    test('payloads reject outside u8', () {
      expect(() => Image(freeMask: -1), throwsArgumentError);
      expect(() => Image(freeMask: 256), throwsArgumentError);
      expect(() => AbsW(w: -1), throwsArgumentError);
      expect(() => AbsW(w: 256), throwsArgumentError);
      expect(() => CfgB(v: -1), throwsArgumentError);
      expect(() => CfgB(v: 1 << 20), throwsArgumentError);
    });

    test('payload band edges accepted', () {
      expect(Image(freeMask: 0), Image(freeMask: 0));
      expect(Image(freeMask: 255).freeMask, 255);
      expect(AbsW(w: 0), AbsW(w: 0));
      expect(CfgB(v: 255).v, 255);
    });

    test('ghost equality and hash', () {
      expect(Image(freeMask: 3), Image(freeMask: 3));
      expect(Image(freeMask: 3).hashCode, Image(freeMask: 3).hashCode);
      expect(Image(freeMask: 3), isNot(Image(freeMask: 4)));
      expect(Image(freeMask: 3) == AbsW(w: 3), isFalse);
      expect(AbsW(w: 3), AbsW(w: 3));
      expect(AbsW(w: 3).hashCode, AbsW(w: 3).hashCode);
      expect(AbsW(w: 3), isNot(AbsW(w: 4)));
      expect(AbsW(w: 3) == 3, isFalse);
      expect(CfgB(v: 8), CfgB(v: 8));
      expect(CfgB(v: 8).hashCode, CfgB(v: 8).hashCode);
      expect(CfgB(v: 8), isNot(CfgB(v: 7)));
      expect(CfgB(v: 8) == 'cfg', isFalse);
    });
  });

  group('total free', () {
    test('out-of-u8 ids are out-of-range no-ops', () {
      final state = _pool().init();
      for (final bad in [-1, -256, 256, 1 << 40]) {
        final (result, next) = _pool().free(state, bad);
        expect(result, Free.outOfRange);
        expect(next, state);
      }
    });

    test('ghost free forwards out-of-band ids too', () {
      final image = Image(freeMask: 0xff);
      for (final bad in [-1, 300]) {
        expect(vosGhostFreeOut(image, bad), Free.outOfRange);
        expect(vosGhostFreeImg(image, bad), image);
      }
    });

    test('freeing a free id is unchanged', () {
      final state = _pool().init();
      final (result, next) = _pool().free(state, 3);
      expect(result, Free.unchanged);
      expect(next, state);
    });
  });

  group('drain behavior', () {
    test('empty pool answers empty forever', () {
      var state = _pool().init();
      for (var i = 0; i < 8; i++) {
        final (result, next) = _pool().alloc(state);
        expect(result, Alloc.id(i));
        state = next;
      }
      for (var i = 0; i < 3; i++) {
        final (result, next) = _pool().alloc(state);
        expect(result, Alloc.empty);
        expect(next, state);
      }
    });

    test('ghost alloc on empty preserves the image', () {
      final image = Image(freeMask: 0);
      expect(vosGhostAllocOut(image), Alloc.empty);
      expect(vosGhostAllocImg(image), image);
    });
  });
}
