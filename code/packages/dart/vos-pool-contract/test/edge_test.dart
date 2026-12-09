/// Edge-case, contract, and boundary tests for `vos-pool-contract`.
library;

import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';
import 'package:test/test.dart';

/// A realistic pool double: an 8-bit bitmap where bit `i`
/// means id `i` is free. Lowest-free allocation.
class BitmapPool implements Pool<int> {
  @override
  int get b => 8;

  @override
  int init() => 0xff;

  @override
  (Alloc, int) alloc(int state) {
    for (var i = 0; i < 8; i++) {
      if (state & (1 << i) != 0) {
        return (Alloc.id(i), state & ~(1 << i));
      }
    }
    return (Alloc.empty, state);
  }

  @override
  (Free, int) free(int state, int id) {
    if (id < 0 || id >= 8) {
      return (Free.outOfRange, state);
    }
    if (state & (1 << id) != 0) {
      return (Free.unchanged, state);
    }
    return (Free.freed, state | (1 << id));
  }
}

void main() {
  group('debug spellings', () {
    test('Alloc debug is pinned bytewise', () {
      expect(Alloc.empty.toString(), 'Empty');
      expect(Alloc.id(0).toString(), 'Id(0)');
      expect(Alloc.id(7).toString(), 'Id(7)');
      expect(Alloc.id(255).toString(), 'Id(255)');
    });

    test('Free debug is pinned bytewise', () {
      expect(Free.freed.toString(), 'Freed');
      expect(Free.unchanged.toString(), 'Unchanged');
      expect(Free.outOfRange.toString(), 'OutOfRange');
    });
  });

  group('validation', () {
    test('Alloc.id rejects negatives', () {
      expect(() => Alloc.id(-1), throwsArgumentError);
      expect(() => Alloc.id(-256), throwsArgumentError);
    });

    test('Alloc.id rejects above 255', () {
      expect(() => Alloc.id(256), throwsArgumentError);
      expect(() => Alloc.id(1 << 40), throwsArgumentError);
    });

    test('Alloc.id accepts the full u8 band', () {
      for (var i = 0; i < 256; i++) {
        expect(Alloc.id(i).toString(), 'Id($i)');
      }
    });
  });

  group('equality', () {
    test('Alloc equality and hash', () {
      expect(Alloc.empty, Alloc.empty);
      expect(Alloc.empty.hashCode, Alloc.empty.hashCode);
      expect(Alloc.id(3), Alloc.id(3));
      expect(Alloc.id(3).hashCode, Alloc.id(3).hashCode);
      expect(Alloc.id(3), isNot(Alloc.id(4)));
      expect(Alloc.empty, isNot(Alloc.id(0)));
      expect(Alloc.id(0), isNot(Alloc.empty));
      expect(Alloc.empty == Free.freed, isFalse);
      expect(Alloc.id(1) == 'Id(1)', isFalse);
      expect(Alloc.empty == 0, isFalse);
    });

    test('Free equality and hash', () {
      expect(Free.freed, Free.freed);
      expect(Free.unchanged, Free.unchanged);
      expect(Free.outOfRange, Free.outOfRange);
      expect(Free.freed.hashCode, Free.freed.hashCode);
      expect(Free.unchanged.hashCode, Free.unchanged.hashCode);
      expect(Free.outOfRange.hashCode, Free.outOfRange.hashCode);
      expect(Free.freed, isNot(Free.unchanged));
      expect(Free.freed, isNot(Free.outOfRange));
      expect(Free.unchanged, isNot(Free.outOfRange));
      expect(Free.freed == Alloc.empty, isFalse);
      expect(Free.unchanged == 'Unchanged', isFalse);
    });
  });

  group('sealed exhaustiveness', () {
    test('switches cover every variant', () {
      String renderAlloc(Alloc a) => switch (a) {
            AllocEmpty() => 'empty',
            AllocId(:final id) => 'id:$id',
          };
      String renderFree(Free f) => switch (f) {
            FreeFreed() => 'freed',
            FreeUnchanged() => 'unchanged',
            FreeOutOfRange() => 'out-of-range',
          };
      expect(renderAlloc(Alloc.empty), 'empty');
      expect(renderAlloc(Alloc.id(9)), 'id:9');
      expect(renderFree(Free.freed), 'freed');
      expect(renderFree(Free.unchanged), 'unchanged');
      expect(renderFree(Free.outOfRange), 'out-of-range');
    });
  });

  group('bitmap double', () {
    test('allocates lowest-free then reports empty', () {
      final pool = BitmapPool();
      expect(pool.b, 8);
      var state = pool.init();
      for (var i = 0; i < 8; i++) {
        final (result, next) = pool.alloc(state);
        expect(result, Alloc.id(i));
        state = next;
      }
      final (result, same) = pool.alloc(state);
      expect(result, Alloc.empty);
      expect(same, state);
    });

    test('free reports all three outcomes', () {
      final pool = BitmapPool();
      var state = pool.init();
      // Freeing a free id is Unchanged.
      final (u, s1) = pool.free(state, 3);
      expect(u, Free.unchanged);
      expect(s1, state);
      // Allocate 3, then freeing it is Freed.
      final (_, s2) = pool.alloc(s1);
      final (_, s3) = pool.alloc(s2);
      final (_, s4) = pool.alloc(s3);
      final (got, s5) = pool.alloc(s4);
      expect(got, Alloc.id(3));
      final (f, s6) = pool.free(s5, 3);
      expect(f, Free.freed);
      // Out-of-range ids (both sides) are OutOfRange.
      for (final bad in [-1, 8, 255, 1 << 30]) {
        final (o, same) = pool.free(s6, bad);
        expect(o, Free.outOfRange);
        expect(same, s6);
      }
    });
  });
}
