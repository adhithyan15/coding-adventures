/// Behavioral mirrors of the Rust `vos-pool-any` test suite:
/// the three `#[test]`s in `tests/behaviour.rs` (the last two
/// are ghost-gated in the reference; the port ships the
/// evidence face unconditionally).
library;

import 'package:coding_adventures_vos_pool_any/vos_pool_any.dart';
import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';
import 'package:test/test.dart';

const _bits = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80];

(Alloc, int) _referenceAlloc(int mask, int choice) {
  final free = [for (var i = 0; i < 8; i++) mask & _bits[i] != 0];
  int? selected;
  if (choice < 8 && free[choice]) {
    selected = choice;
  } else {
    for (var id = 0; id < 8; id++) {
      if (free[id]) {
        selected = id;
        break;
      }
    }
  }
  if (selected == null) {
    return (Alloc.empty, mask);
  }
  return (Alloc.id(selected), mask & ~_bits[selected]);
}

(Free, int) _referenceFree(int mask, int id) {
  if (id >= 8) {
    return (Free.outOfRange, mask);
  }
  final bit = _bits[id];
  if (mask & bit != 0) {
    return (Free.unchanged, mask);
  } else {
    return (Free.freed, mask | bit);
  }
}

void main() {
  group('mirrors', () {
    test('trait shape and default oracle are usable without ghost', () {
      final pool = AnyPool();
      expect(pool.b, 8);
      var state = pool.init();
      for (var expected = 0; expected < 8; expected++) {
        final (actual, next) = pool.alloc(state);
        expect(actual, Alloc.id(expected));
        state = next;
      }
      expect(pool.alloc(state), (Alloc.empty, state));

      final (freed, withZeroFree) = pool.free(state, 0);
      expect(freed, Free.freed);
      expect(
        pool.free(withZeroFree, 0),
        (Free.unchanged, withZeroFree),
      );
      expect(
        pool.free(withZeroFree, 255),
        (Free.outOfRange, withZeroFree),
      );

      final (allocated, emptyAgain) = pool.alloc(withZeroFree);
      expect(allocated, Alloc.id(0));
      expect(pool.alloc(emptyAgain), (Alloc.empty, emptyAgain));
    });

    test('every mask and oracle pair matches an independent reference', () {
      expect(vosGhostCfgB().v, 8);
      expect(
        vosGhostInit(),
        Image(mask: 0xff, lastchoice: 0),
      );

      for (var rawMask = 0; rawMask <= 255; rawMask++) {
        final mask = rawMask;
        for (var rawChoice = 0; rawChoice <= 255; rawChoice++) {
          final choice = rawChoice;
          final image = Image(mask: mask, lastchoice: choice);
          final (expectedOut, expectedMask) = _referenceAlloc(mask, choice);
          expect(
            vosGhostAllocOut(image),
            expectedOut,
            reason: 'mask=${mask.toRadixString(16)}, choice=$choice',
          );
          final after = vosGhostAllocImg(image);
          expect(
            after,
            Image(mask: expectedMask, lastchoice: choice),
          );
          expect(vosGhostAlphaW(image), AbsW(w: mask));

          if (expectedOut case AllocId(:final id)) {
            final returned = vosGhostFreeOut(after, id);
            expect(returned, Free.freed);
            final restored = vosGhostFreeImg(after, id);
            expect(restored, image);
            expect(restored.mask, mask);
            expect(restored.lastchoice, choice);
          } else {
            expect(after, image);
          }
        }
      }
    });

    test('free matches the reference for every mask and byte id', () {
      for (var rawMask = 0; rawMask <= 255; rawMask++) {
        final mask = rawMask;
        for (var rawId = 0; rawId <= 255; rawId++) {
          final id = rawId;
          // Include oracle values at both pool edges, outside the pool, at the
          // target id, and at the invalid-byte boundary.
          for (final choice in [0, id, 7, 8, 255]) {
            final image = Image(mask: mask, lastchoice: choice);
            final (expectedOut, expectedMask) = _referenceFree(mask, id);
            expect(vosGhostFreeOut(image, id), expectedOut);
            expect(
              vosGhostFreeImg(image, id),
              Image(mask: expectedMask, lastchoice: choice),
              reason: 'mask=${mask.toRadixString(16)}, id=$id, choice=$choice',
            );
          }
        }
      }
    });
  });
}
