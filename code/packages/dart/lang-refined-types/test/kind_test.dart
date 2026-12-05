/// Mirrors of the reference `kind` tests (7 tests).
library;

import 'package:coding_adventures_lang_refined_types/lang_refined_types.dart';
import 'package:test/test.dart';

void main() {
  group('kind', () {
    test('from type hint round trips', () {
      for (final s in [
        'i64',
        'i8',
        'i16',
        'i32',
        'u8',
        'u16',
        'u32',
        'u64',
        'f32',
        'f64',
        'bool',
        'nil',
        'str',
        'any'
      ]) {
        final k = Kind.fromTypeHint(s);
        expect(k.asTypeHint(), equals(s), reason: 'round-trip failed for $s');
      }
    });

    test('unknown type hint becomes class id', () {
      final k = Kind.fromTypeHint('MyClass');
      expect(k, equals(const KindClassId('MyClass')));
      expect(k.asTypeHint(), equals('MyClass'));
    });

    test('is solver supported', () {
      expect(const KindInt().isSolverSupported(), isTrue);
      expect(const KindI8().isSolverSupported(), isTrue);
      expect(const KindBool().isSolverSupported(), isTrue);
      expect(const KindFloat().isSolverSupported(), isFalse);
      expect(const KindStr().isSolverSupported(), isFalse);
      expect(const KindAny().isSolverSupported(), isFalse);
    });

    test('integer bounds for bounded kinds', () {
      expect(const KindI8().integerBounds(),
          equals((BigInt.from(-128), BigInt.from(127))));
      expect(const KindU8().integerBounds(),
          equals((BigInt.zero, BigInt.from(255))));
      expect(const KindU64().integerBounds(),
          equals((BigInt.zero, (BigInt.one << 64) - BigInt.one)));
      // Unbounded int has no bounds.
      expect(const KindInt().integerBounds(), isNull);
      // Bool is not a bounded integer.
      expect(const KindBool().integerBounds(), isNull);
    });

    test('is integer', () {
      expect(const KindInt().isInteger(), isTrue);
      expect(const KindU8().isInteger(), isTrue);
      expect(const KindBool().isInteger(), isFalse);
      expect(const KindFloat().isInteger(), isFalse);
    });

    test('display', () {
      expect(const KindInt().toString(), equals('i64'));
      expect(const KindBool().toString(), equals('bool'));
      expect(const KindClassId('Foo').toString(), equals('Foo'));
    });

    test('kind eq and hash works in hashset', () {
      final s = <Kind>{};
      s.add(const KindInt());
      s.add(const KindBool());
      s.add(const KindInt()); // duplicate
      expect(s.length, equals(2));
    });
  });
}
