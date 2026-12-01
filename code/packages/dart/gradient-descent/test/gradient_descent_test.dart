import 'dart:io';
import 'dart:math';

import 'package:coding_adventures_gradient_descent/gradient_descent.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectThrowsCode(
  void Function() fn,
  GradientDescentErrorCode code,
) {
  try {
    fn();
  } on InvalidGradientDescentInputError catch (err) {
    expect(err.errorCode).toBe(code);
    expect(err.errorId).toBe(code.errorId);
    return;
  } catch (err) {
    throw BootstrapAssertionError(
      'expected InvalidGradientDescentInputError(${code.errorId}), '
      'got ${err.runtimeType}: $err',
    );
  }
  throw BootstrapAssertionError(
    'expected InvalidGradientDescentInputError(${code.errorId}), '
    'but function returned normally',
  );
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('ml02-spec/parity-vector-matches-within-1e-12-and-bit-exactly', (_) {
      final weights = [1.0, -0.5, 2.0];
      final gradients = [0.1, -0.2, 0.0];
      const lr = 0.1;
      final result = sgd(weights, gradients, lr);
      final expected = [0.99, -0.48, 2.0];
      expect(result).toHaveLength(3);
      for (var i = 0; i < 3; i++) {
        expect(result[i]).toBeCloseTo(expected[i], 12);
        // Unfused reference: multiply, round, subtract, round.
        final step = lr * gradients[i];
        expect(result[i]).toBe(weights[i] - step);
      }
      return const Pass();
    })
    ..add('ml02-spec/dyadic-witness-is-exact', (_) {
      expect(sgd([1.0, -0.5, 2.0], [0.5, -0.25, 0.0], 0.5))
          .toEqual([0.75, -0.375, 2.0]);
      return const Pass();
    })
    ..add('ml02-spec/result-is-unmodifiable-and-inputs-not-mutated', (_) {
      final weights = [1.0, 2.0];
      final gradients = [0.5, 0.25];
      final result = sgd(weights, gradients, 0.5);
      expect(() => result[0] = 9.0).toThrow(UnsupportedError);
      expect(weights).toEqual([1.0, 2.0]);
      expect(gradients).toEqual([0.5, 0.25]);
      return const Pass();
    })
    ..add('ml02-spec/package-metadata-is-exported', (_) {
      expect(gradientDescentVersion).toBe('0.1.0');
      expect(maxVectorLength).toBe(1048576);
      return const Pass();
    })
    ..add('security-resilience/class-1-validation-precedence-deterministic',
        (_) {
      // length-mismatch beats empty-input
      _expectThrowsCode(
        () => sgd([], [1.0], 0.1),
        GradientDescentErrorCode.lengthMismatch,
      );
      // empty-input beats non-finite learning rate
      _expectThrowsCode(
        () => sgd([], [], double.nan),
        GradientDescentErrorCode.emptyInput,
      );
      // input-too-large beats non-finite learning rate
      final big = List<double>.filled(maxVectorLength + 1, 0.0);
      _expectThrowsCode(
        () => sgd(big, big, double.nan),
        GradientDescentErrorCode.inputTooLarge,
      );
      // non-finite learning rate beats non-finite input
      _expectThrowsCode(
        () => sgd([double.nan], [1.0], double.infinity),
        GradientDescentErrorCode.nonFiniteLearningRate,
      );
      // non-finite input (anywhere) beats overflow (earlier element)
      _expectThrowsCode(
        () => sgd([1e308, 1.0], [-1e308, double.nan], 1.0),
        GradientDescentErrorCode.nonFiniteInput,
      );
      return const Pass();
    })
    ..add('security-resilience/class-2-cwe-400-pre-allocation-ceiling', (_) {
      final atLimit = List<double>.filled(maxVectorLength, 1.0);
      final result = sgd(atLimit, atLimit, 0.5);
      expect(result).toHaveLength(maxVectorLength);
      expect(result.first).toBe(0.5);
      final overLimit = List<double>.filled(maxVectorLength + 1, 1.0);
      _expectThrowsCode(
        () => sgd(overLimit, overLimit, 0.5),
        GradientDescentErrorCode.inputTooLarge,
      );
      return const Pass();
    })
    ..add('security-resilience/class-3-cwe-682-nan-infinity-and-overflow', (_) {
      for (final bad in [
        double.nan,
        double.infinity,
        double.negativeInfinity,
      ]) {
        _expectThrowsCode(
          () => sgd([1.0], [1.0], bad),
          GradientDescentErrorCode.nonFiniteLearningRate,
        );
        _expectThrowsCode(
          () => sgd([bad], [1.0], 0.1),
          GradientDescentErrorCode.nonFiniteInput,
        );
        _expectThrowsCode(
          () => sgd([1.0], [bad], 0.1),
          GradientDescentErrorCode.nonFiniteInput,
        );
      }
      _expectThrowsCode(
        () => sgd([1e308], [-1e308], 1.0),
        GradientDescentErrorCode.numericOverflow,
      );
      // Overflow inside the multiply step is refused as well.
      _expectThrowsCode(
        () => sgd([0.0], [1e200], 1e200),
        GradientDescentErrorCode.numericOverflow,
      );
      return const Pass();
    })
    ..add('security-resilience/class-4-aliasing-and-mutation-isolation', (_) {
      final x = [1.0, -2.0, 4.0];
      final result = sgd(x, x, 0.5);
      expect(result).toEqual([0.5, -1.0, 2.0]);
      expect(x).toEqual([1.0, -2.0, 4.0]);
      x[0] = 100.0;
      expect(result[0]).toBe(0.5);
      return const Pass();
    })
    ..add('security-resilience/class-5-cwe-209-payload-blind-diagnostics', (_) {
      const sentinelWeight = 13371337.0;
      const sentinelRate = 0.4242;
      final weights = List<double>.filled(7, sentinelWeight);
      final gradients = List<double>.filled(7, double.nan);
      final forbidden = [
        sentinelWeight.toString(),
        '13371337',
        sentinelRate.toString(),
        '7',
      ];
      final failures = <Object>[];
      for (final run in <void Function()>[
        () => sgd(weights, gradients, sentinelRate),
        () => sgd(weights, [1.0], sentinelRate),
        () => sgd([sentinelWeight], [1.0], double.nan),
      ]) {
        try {
          run();
        } on InvalidGradientDescentInputError catch (e) {
          failures.add(e);
          for (final text in [e.message.toString(), e.toString()]) {
            for (final secret in forbidden) {
              expect(text.contains(secret)).toBeFalsy();
            }
          }
          expect(e.invalidValue).toBeNull();
          expect(e.name).toBeNull();
        }
      }
      expect(failures).toHaveLength(3);
      return const Pass();
    })
    ..add('security-resilience/every-error-code-has-stable-id-and-message',
        (_) {
      final ids = GradientDescentErrorCode.values.map((c) => c.errorId).toSet();
      expect(ids).toHaveLength(GradientDescentErrorCode.values.length);
      expect(GradientDescentErrorCode.nullInput.errorId).toBe('null-input');
      for (final code in GradientDescentErrorCode.values) {
        final error = InvalidGradientDescentInputError(code);
        expect(error.message).toBe(code.message);
        expect(error).toBeInstanceOf<GradientDescentError>();
        expect(error).toBeInstanceOf<ArgumentError>();
      }
      return const Pass();
    })
    ..add('prng-dyadic-linearity/two-steps-equal-one-step-with-sum', (_) {
      final rng = Random(0xC0FFEE);
      // Dyadic values k / 2^m with small k keep every product and sum exact
      // in binary64, so the identity must hold bit-for-bit.
      double dyadic(int maxK, int shift) =>
          (rng.nextInt(2 * maxK + 1) - maxK) / (1 << shift);
      for (var iteration = 0; iteration < 500; iteration++) {
        final length = 1 + rng.nextInt(16);
        final weights = List<double>.generate(length, (_) => dyadic(64, 4));
        final gradients = List<double>.generate(length, (_) => dyadic(64, 4));
        final a = dyadic(8, 3);
        final b = dyadic(8, 3);
        final twoSteps = sgd(sgd(weights, gradients, a), gradients, b);
        final oneStep = sgd(weights, gradients, a + b);
        expect(twoSteps).toEqual(oneStep);
      }
      return const Pass();
    })
    ..add('adversarial-fuzz/10000-iterations-finite-or-known-error', (_) {
      final rng = Random(0x5EED1234);
      const specials = [
        double.nan,
        double.infinity,
        double.negativeInfinity,
        0.0,
        -0.0,
        1e308,
        -1e308,
        4.9e-324,
        double.maxFinite,
        double.minPositive,
      ];
      double pick() => rng.nextInt(4) == 0
          ? specials[rng.nextInt(specials.length)]
          : (rng.nextDouble() - 0.5) * 1e6;
      final known = GradientDescentErrorCode.values.toSet();
      var accepted = 0;
      var rejected = 0;
      for (var iteration = 0; iteration < 10000; iteration++) {
        final wLen = rng.nextInt(9);
        final gLen = rng.nextInt(10) == 0 ? rng.nextInt(9) : wLen;
        final weights = List<double>.generate(wLen, (_) => pick());
        final gradients = List<double>.generate(gLen, (_) => pick());
        final lr = pick();
        try {
          final result = sgd(weights, gradients, lr);
          expect(result).toHaveLength(wLen);
          expect(result.every((v) => v.isFinite)).toBeTruthy();
          accepted++;
        } on InvalidGradientDescentInputError catch (e) {
          expect(known.contains(e.errorCode)).toBeTruthy();
          rejected++;
        }
      }
      expect(accepted).toBeGreaterThan(0);
      expect(rejected).toBeGreaterThan(0);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
