/// Edge-case, contract, and boundary tests for `vos-pool-any`.
library;

import 'package:coding_adventures_vos_pool_any/vos_pool_any.dart';
import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';
import 'package:test/test.dart';

AnyPool _pool() => AnyPool();

void main() {
  group('debug spellings', () {
    test('State debug is pinned bytewise', () {
      expect(
        _pool().init().toString(),
        'State { mask: 255, lastchoice: 0 }',
      );
      final (_, s1) = _pool().alloc(_pool().init());
      expect(s1.toString(), 'State { mask: 254, lastchoice: 0 }');
    });

    test('ghost debug is pinned bytewise', () {
      expect(
        Image(mask: 3, lastchoice: 200).toString(),
        'Image { mask: 3, lastchoice: 200 }',
      );
      expect(AbsW(w: 1).toString(), 'AbsW { w: 1 }');
      expect(CfgB(v: 8).toString(), 'CfgB { v: 8 }');
    });

    test('ghost entry points render', () {
      expect(
        vosGhostInit().toString(),
        'Image { mask: 255, lastchoice: 0 }',
      );
      expect(vosGhostCfgB().toString(), 'CfgB { v: 8 }');
      expect(
        vosGhostAlphaW(Image(mask: 19, lastchoice: 200)).toString(),
        'AbsW { w: 19 }',
      );
    });
  });

  group('oracle engagement', () {
    test('free oracle choice wins', () {
      final image = Image(mask: 0xff, lastchoice: 5);
      expect(vosGhostAllocOut(image), Alloc.id(5));
      expect(
        vosGhostAllocImg(image),
        Image(mask: 0xff & ~0x20, lastchoice: 5),
      );
    });

    test('occupied oracle falls back to lowest', () {
      final image = Image(mask: 0xdf, lastchoice: 5);
      expect(vosGhostAllocOut(image), Alloc.id(0));
      expect(
        vosGhostAllocImg(image),
        Image(mask: 0xde, lastchoice: 5),
      );
    });

    test('out-of-range oracle falls back to lowest', () {
      for (final choice in [8, 200, 255]) {
        final image = Image(mask: 0xf0, lastchoice: choice);
        expect(vosGhostAllocOut(image), Alloc.id(4));
        expect(vosGhostAllocImg(image).lastchoice, choice);
      }
    });

    test('oracle preserved through alloc and free', () {
      final image = Image(mask: 0xff, lastchoice: 200);
      expect(vosGhostAllocImg(image).lastchoice, 200);
      expect(vosGhostFreeImg(image, 3).lastchoice, 200);
      expect(vosGhostFreeImg(image, 99).lastchoice, 200);
    });

    test('production oracle stays zero forever', () {
      var state = _pool().init();
      for (var i = 0; i < 8; i++) {
        state = _pool().alloc(state).$2;
      }
      for (var id = 0; id < 8; id++) {
        state = _pool().free(state, id).$2;
      }
      state = _pool().alloc(state).$2;
      expect(state.toString(), 'State { mask: 254, lastchoice: 0 }');
    });

    test('production alloc is lowest-first', () {
      // Free 5 and 3 back into the empty pool: alloc takes 3.
      var state = _pool().init();
      for (var i = 0; i < 8; i++) {
        state = _pool().alloc(state).$2;
      }
      state = _pool().free(state, 5).$2;
      state = _pool().free(state, 3).$2;
      final (result, _) = _pool().alloc(state);
      expect(result, Alloc.id(3));
    });
  });

  group('state equality', () {
    test('same mask is equal', () {
      final a = _pool().init();
      final b = _pool().init();
      expect(a, b);
      expect(a.hashCode, b.hashCode);
      final (_, c) = _pool().alloc(a);
      expect(c, isNot(a));
      expect(a == 'state', isFalse);
    });
  });

  group('ghost validation', () {
    test('payloads reject outside u8', () {
      expect(() => Image(mask: -1, lastchoice: 0), throwsArgumentError);
      expect(() => Image(mask: 256, lastchoice: 0), throwsArgumentError);
      expect(() => Image(mask: 0, lastchoice: -1), throwsArgumentError);
      expect(() => Image(mask: 0, lastchoice: 256), throwsArgumentError);
      expect(() => AbsW(w: -1), throwsArgumentError);
      expect(() => AbsW(w: 256), throwsArgumentError);
      expect(() => CfgB(v: -1), throwsArgumentError);
      expect(() => CfgB(v: 1 << 20), throwsArgumentError);
    });

    test('payload band edges accepted', () {
      expect(Image(mask: 0, lastchoice: 0), Image(mask: 0, lastchoice: 0));
      expect(Image(mask: 255, lastchoice: 255).mask, 255);
      expect(AbsW(w: 0), AbsW(w: 0));
      expect(CfgB(v: 255).v, 255);
    });

    test('ghost equality and hash', () {
      expect(
        Image(mask: 3, lastchoice: 4),
        Image(mask: 3, lastchoice: 4),
      );
      expect(
        Image(mask: 3, lastchoice: 4).hashCode,
        Image(mask: 3, lastchoice: 4).hashCode,
      );
      expect(
        Image(mask: 3, lastchoice: 4),
        isNot(Image(mask: 5, lastchoice: 4)),
      );
      expect(
        Image(mask: 3, lastchoice: 4),
        isNot(Image(mask: 3, lastchoice: 6)),
      );
      expect(Image(mask: 3, lastchoice: 4) == AbsW(w: 3), isFalse);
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
      final image = Image(mask: 0xff, lastchoice: 7);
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
      final image = Image(mask: 0, lastchoice: 200);
      expect(vosGhostAllocOut(image), Alloc.empty);
      expect(vosGhostAllocImg(image), image);
    });
  });
}
