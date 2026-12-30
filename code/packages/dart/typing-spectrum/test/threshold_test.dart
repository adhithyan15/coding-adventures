/// Mirrors of the reference `threshold` tests.
library;

import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:coding_adventures_typing_spectrum/typing_spectrum.dart';
import 'package:test/test.dart';

void main() {
  group('threshold', () {
    test('fully typed threshold is zero', () {
      final t = JitPromotionThreshold.forTier(const FullyTyped());
      expect(t.callCount, equals(thresholdFullyTyped));
    });

    test('untyped threshold is hundred', () {
      final t = JitPromotionThreshold.forTier(const Untyped());
      expect(t.callCount, equals(thresholdUntyped));
    });

    test('partial at one is ten', () {
      final t = JitPromotionThreshold.forTier(const Partial(1.0));
      expect(t.callCount, equals(10));
    });

    test('partial at zero is hundred', () {
      final t = JitPromotionThreshold.forTier(const Partial(0.0));
      expect(t.callCount, equals(100));
    });

    test('partial at half is fifty five', () {
      final t = JitPromotionThreshold.forTier(const Partial(0.5));
      // 10 + 90 × 0.5 = 55
      expect(t.callCount, equals(55));
    });

    test('partial interpolates monotonically', () {
      // Higher typed fraction → lower threshold.
      const fracs = [0.0, 0.1, 0.25, 0.5, 0.75, 0.9, 1.0];
      var prev = 0xFFFFFFFF;
      for (final f in fracs) {
        final t = JitPromotionThreshold.forTier(Partial(f));
        expect(
          t.callCount <= prev,
          isTrue,
          reason:
              'threshold non-monotonic at fraction=$f: ${t.callCount} > $prev',
        );
        prev = t.callCount;
      }
    });

    test('should promote at exactly threshold', () {
      const t = JitPromotionThreshold(callCount: 10);
      expect(t.shouldPromote(10), isTrue);
      expect(t.shouldPromote(9), isFalse);
    });

    test('should promote zero threshold always true', () {
      const t = JitPromotionThreshold(callCount: 0);
      expect(t.shouldPromote(0), isTrue);
      expect(t.shouldPromote(1000000), isTrue);
    });

    test('label matches expected strings', () {
      expect(
        const JitPromotionThreshold(callCount: 0).label(),
        equals('compile-before-first-call'),
      );
      expect(
        const JitPromotionThreshold(callCount: 10).label(),
        equals('after-10-calls'),
      );
      expect(
        const JitPromotionThreshold(callCount: 100).label(),
        equals('after-100-calls'),
      );
    });
  });
}
