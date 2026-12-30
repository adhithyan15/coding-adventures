/// Mirrors of the reference `mode` tests.
library;

import 'package:coding_adventures_iir_type_checker/iir_type_checker.dart';
import 'package:coding_adventures_typing_spectrum/typing_spectrum.dart';
import 'package:test/test.dart';

void main() {
  group('mode', () {
    test('fully typed recommends aot no profile', () {
      expect(
        CompilationMode.recommendedFor(const FullyTyped()),
        equals(CompilationMode.AotNoProfile),
      );
    });

    test('partial high recommends aot no profile', () {
      expect(
        CompilationMode.recommendedFor(const Partial(0.70)),
        equals(CompilationMode.AotNoProfile),
      );
      expect(
        CompilationMode.recommendedFor(const Partial(0.99)),
        equals(CompilationMode.AotNoProfile),
      );
    });

    test('partial low recommends jit', () {
      expect(
        CompilationMode.recommendedFor(const Partial(0.69)),
        equals(CompilationMode.Jit),
      );
      expect(
        CompilationMode.recommendedFor(const Partial(0.10)),
        equals(CompilationMode.Jit),
      );
    });

    test('untyped recommends jit', () {
      expect(
        CompilationMode.recommendedFor(const Untyped()),
        equals(CompilationMode.Jit),
      );
    });

    test('deopt requirement correct', () {
      expect(CompilationMode.TreeWalking.requiresDeopt(), isFalse);
      expect(CompilationMode.AotNoProfile.requiresDeopt(), isFalse);
      expect(CompilationMode.AotWithPgo.requiresDeopt(), isTrue);
      expect(CompilationMode.Jit.requiresDeopt(), isTrue);
      expect(CompilationMode.JitThenAotWithPgo.requiresDeopt(), isTrue);
    });

    test('profile input correct', () {
      expect(CompilationMode.TreeWalking.requiresProfileInput(), isFalse);
      expect(CompilationMode.AotNoProfile.requiresProfileInput(), isFalse);
      expect(CompilationMode.Jit.requiresProfileInput(), isFalse);
      expect(CompilationMode.AotWithPgo.requiresProfileInput(), isTrue);
      expect(CompilationMode.JitThenAotWithPgo.requiresProfileInput(), isTrue);
    });

    test('profile write correct', () {
      expect(CompilationMode.TreeWalking.writesProfile(), isFalse);
      expect(CompilationMode.AotNoProfile.writesProfile(), isFalse);
      expect(CompilationMode.AotWithPgo.writesProfile(), isFalse);
      expect(CompilationMode.Jit.writesProfile(), isTrue);
      expect(CompilationMode.JitThenAotWithPgo.writesProfile(), isTrue);
    });

    test('speedup range is sensible', () {
      for (final tier in [
        const FullyTyped(),
        const Partial(0.5),
        const Untyped(),
      ]) {
        for (final mode in CompilationMode.values) {
          final (lo, hi) = mode.expectedSpeedupOverInterp(tier);
          expect(
            lo <= hi,
            isTrue,
            reason: 'mode=$mode, tier=$tier: lo=$lo > hi=$hi',
          );
          expect(lo >= 1, isTrue, reason: 'speedup below 1× for $mode');
        }
      }
    });

    test('display matches short name', () {
      expect(CompilationMode.AotNoProfile.toString(), equals('aot-no-profile'));
      expect(CompilationMode.Jit.toString(), equals('jit'));
    });
  });
}
