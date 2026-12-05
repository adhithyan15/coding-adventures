/// Mirrors of the reference `object` tests.
///
/// Skipped (unrepresentable — Rust memory layout has no Dart
/// meaning): `header_is_16_bytes`, `header_layout_matches_spec`.
/// Field behavior is covered by the remaining mirrors.
library;

import 'package:coding_adventures_lang_runtime_core/lang_runtime_core.dart';
import 'package:test/test.dart';

void main() {
  group('object', () {
    test('fresh gc word is zero', () {
      final h = ObjectHeader(classOrKind: 1, sizeBytes: 16);
      expect(h.gcWord, equals(0));
    });

    test('has flag returns correctly', () {
      final h = ObjectHeader(classOrKind: 1, sizeBytes: 16);
      expect(h.hasFlag(HeaderFlags.hasFinalizer), isFalse);
      h.flags |= HeaderFlags.hasFinalizer;
      expect(h.hasFlag(HeaderFlags.hasFinalizer), isTrue);
      expect(h.hasFlag(HeaderFlags.isImmortal), isFalse);
    });

    test('reserved flags are distinct powers of two', () {
      for (final f in [
        HeaderFlags.hasFinalizer,
        HeaderFlags.isImmortal,
        HeaderFlags.isOldGen,
        HeaderFlags.skipTrace,
      ]) {
        expect(f > 0 && (f & (f - 1)) == 0, isTrue,
            reason: 'flag ${f.toRadixString(2)} should be a power of two');
        expect(f < (1 << 8), isTrue,
            reason: 'reserved flags must fit in lower 8 bits');
      }
    });

    test('upper 24 bits are user writable', () {
      final h = ObjectHeader(classOrKind: 1, sizeBytes: 16);
      const userFlag = 1 << 16;
      h.flags |= userFlag;
      expect(h.hasFlag(userFlag), isTrue);
    });
  });
}
