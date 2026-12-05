/// Mirrors of the reference `tier` tests.
library;

import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:test/test.dart';

void main() {
  group('tier', () {
    test('fromFraction zero is untyped', () {
      expect(TypingTier.fromFraction(0.0), equals(const Untyped()));
    });

    test('fromFraction one is fully typed', () {
      expect(TypingTier.fromFraction(1.0), equals(const FullyTyped()));
    });

    test('fromFraction negative clamps to untyped', () {
      expect(TypingTier.fromFraction(-0.5), equals(const Untyped()));
    });

    test('fromFraction over one clamps to fully typed', () {
      expect(TypingTier.fromFraction(1.5), equals(const FullyTyped()));
    });

    test('partial rounds to two decimals', () {
      final t = TypingTier.fromFraction(0.666666);
      expect(t, equals(const Partial(0.67)));
    });

    test('display untyped', () {
      expect(const Untyped().toString(), equals('Untyped'));
    });

    test('display fully typed', () {
      expect(const FullyTyped().toString(), equals('FullyTyped'));
    });

    test('display partial', () {
      expect(const Partial(0.5).toString(), equals('Partial(50%)'));
    });

    test('typedFraction boundaries', () {
      expect(const Untyped().typedFraction(), equals(0.0));
      expect(const FullyTyped().typedFraction(), equals(1.0));
      expect((const Partial(0.3).typedFraction() - 0.3).abs(), lessThan(1e-4));
    });

    test('isFullyTyped only for fully typed', () {
      expect(const FullyTyped().isFullyTyped(), isTrue);
      expect(const Untyped().isFullyTyped(), isFalse);
      expect(const Partial(0.99).isFullyTyped(), isFalse);
    });

    test('isUntyped only for untyped', () {
      expect(const Untyped().isUntyped(), isTrue);
      expect(const FullyTyped().isUntyped(), isFalse);
      expect(const Partial(0.01).isUntyped(), isFalse);
    });
  });
}
