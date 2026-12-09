/// Behavioral mirrors of the Rust `vos-pool-bitmap` test suite:
/// the five `#[test]`s in `tests/behaviour.rs` (the fifth is
/// ghost-gated in the reference; the port ships the evidence
/// face unconditionally).
library;

import 'package:coding_adventures_vos_pool_bitmap/vos_pool_bitmap.dart';
import 'package:coding_adventures_vos_pool_contract/vos_pool_contract.dart';
import 'package:test/test.dart';

BitmapPool _pool() => BitmapPool();

const _bits = [0x01, 0x02, 0x04, 0x08, 0x10, 0x20, 0x40, 0x80];

int? _lowestFree(List<bool> reference) {
  for (var id = 0; id < 8; id++) {
    if (reference[id]) {
      return id;
    }
  }
  return null;
}

/// Compare the entire public behavior of a state with an independent set model.
void _matchesReference(Bitmap state, List<bool> reference) {
  var probe = state;
  final remaining = List.of(reference);

  for (var i = 0; i < 8; i++) {
    final expected = _lowestFree(remaining);
    final (actual, next) = _pool().alloc(probe);
    if (expected == null) {
      expect(actual, Alloc.empty);
    } else {
      expect(actual, Alloc.id(expected));
      remaining[expected] = false;
    }
    probe = next;
  }

  expect(_lowestFree(remaining), isNull);
  expect(_pool().alloc(probe), (Alloc.empty, probe));
}

/// Build an arbitrary test state through the interface, checking each setup step.
(Bitmap, List<bool>) _stateFromMask(int mask) {
  var state = _pool().init();
  final reference = List.filled(8, true);
  _matchesReference(state, reference);

  // Empty the initial pool through its actual public allocator.
  for (var i = 0; i < 8; i++) {
    final id = _lowestFree(reference)!;
    final (result, next) = _pool().alloc(state);
    expect(result, Alloc.id(id));
    reference[id] = false;
    state = next;
    _matchesReference(state, reference);
  }

  // Recreate the requested mask with valid frees, again checking every step.
  for (var id = 0; id < 8; id++) {
    if (mask & _bits[id] != 0) {
      final (result, next) = _pool().free(state, id);
      expect(result, Free.freed);
      reference[id] = true;
      state = next;
      _matchesReference(state, reference);
    }
  }

  return (state, reference);
}

void main() {
  group('mirrors', () {
    test('shape is eight and init makes every id free', () {
      expect(_pool().b, 8);
      final state = _pool().init();
      _matchesReference(state, List.filled(8, true));
    });

    test('alloc matches the independent model for all 256 states', () {
      for (var rawMask = 0; rawMask <= 255; rawMask++) {
        final (state, reference) = _stateFromMask(rawMask);
        final expected = _lowestFree(reference);
        final (actual, next) = _pool().alloc(state);

        if (expected == null) {
          expect(actual, Alloc.empty);
        } else {
          expect(actual, Alloc.id(expected));
          reference[expected] = false;
        }
        _matchesReference(next, reference);
      }
    });

    test('free matches the independent model for every mask and byte id', () {
      for (var rawMask = 0; rawMask <= 255; rawMask++) {
        final mask = rawMask;
        for (var rawId = 0; rawId <= 255; rawId++) {
          final id = rawId;
          final (state, reference) = _stateFromMask(mask);

          final Free expected;
          if (id >= _pool().b) {
            expected = Free.outOfRange;
          } else if (reference[id]) {
            expected = Free.unchanged;
          } else {
            reference[id] = true;
            expected = Free.freed;
          }

          final (actual, next) = _pool().free(state, id);
          expect(
            actual,
            expected,
            reason: 'mask=${mask.toRadixString(16)}, id=$id',
          );
          _matchesReference(next, reference);
        }
      }
    });

    test('allocating then freeing the lowest id restores each nonempty mask',
        () {
      for (var rawMask = 1; rawMask <= 255; rawMask++) {
        final (state, reference) = _stateFromMask(rawMask);
        final id = _lowestFree(reference)!;
        final (allocated, afterAlloc) = _pool().alloc(state);
        expect(allocated, Alloc.id(id));
        reference[id] = false;
        _matchesReference(afterAlloc, reference);

        final (freed, restored) = _pool().free(afterAlloc, id);
        expect(freed, Free.freed);
        reference[id] = true;
        _matchesReference(restored, reference);
        expect(restored, state);
      }
    });

    test('evidence wrappers forward and preserve the bitmap image', () {
      expect(vosGhostCfgB(), CfgB(v: 8));
      expect(vosGhostInit(), Image(freeMask: 0xff));

      for (var rawMask = 0; rawMask <= 255; rawMask++) {
        final mask = rawMask;
        final image = Image(freeMask: mask);
        expect(vosGhostAlphaW(image), AbsW(w: mask));

        final int? expected;
        if (mask & 0x01 != 0) {
          expected = 0;
        } else if (mask & 0x02 != 0) {
          expected = 1;
        } else if (mask & 0x04 != 0) {
          expected = 2;
        } else if (mask & 0x08 != 0) {
          expected = 3;
        } else if (mask & 0x10 != 0) {
          expected = 4;
        } else if (mask & 0x20 != 0) {
          expected = 5;
        } else if (mask & 0x40 != 0) {
          expected = 6;
        } else if (mask & 0x80 != 0) {
          expected = 7;
        } else {
          expected = null;
        }

        if (expected == null) {
          expect(vosGhostAllocOut(image), Alloc.empty);
          expect(vosGhostAllocImg(image), image);
        } else {
          expect(vosGhostAllocOut(image), Alloc.id(expected));
          expect(
            vosGhostAllocImg(image).freeMask,
            mask & ~_bits[expected],
          );
        }

        for (var rawId = 0; rawId <= 255; rawId++) {
          final id = rawId;
          final Free expectedFree;
          if (id >= 8) {
            expectedFree = Free.outOfRange;
          } else if (mask & _bits[id] != 0) {
            expectedFree = Free.unchanged;
          } else {
            expectedFree = Free.freed;
          }
          final expectedMask =
              expectedFree == Free.freed ? mask | _bits[id] : mask;
          expect(vosGhostFreeOut(image, id), expectedFree);
          expect(vosGhostFreeImg(image, id).freeMask, expectedMask);
        }
      }
    });
  });
}
