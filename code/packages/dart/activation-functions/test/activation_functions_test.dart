import 'dart:io';
import 'dart:math' as math;

import 'package:coding_adventures_activation_functions/coding_adventures_activation_functions.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

// Reference values taken from the Rust activation-functions crate's tests.
const tol = 1e-12;

void _expectCloseTo(double actual, double expected, double tolerance) {
  expect(actual.isNaN).toBeFalsy();
  expect((actual - expected).abs()).toBeLessThanOrEqual(tolerance);
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('linear/is_the_identity', (_) {
      _expectCloseTo(linear(-3.0), -3.0, tol);
      _expectCloseTo(linear(0.0), 0.0, tol);
      _expectCloseTo(linear(5.0), 5.0, tol);
      return const Pass();
    })
    ..add('linear/derivative_is_always_1', (_) {
      for (final x in [-3.0, 0.0, 5.0]) {
        _expectCloseTo(linearDerivative(x), 1.0, tol);
      }
      return const Pass();
    })
    ..add('sigmoid/matches_reference_values', (_) {
      _expectCloseTo(sigmoid(0.0), 0.5, tol);
      _expectCloseTo(sigmoid(1.0), 0.7310585786300049, tol);
      _expectCloseTo(sigmoid(-1.0), 0.2689414213699951, tol);
      _expectCloseTo(sigmoid(10.0), 0.9999546021312976, tol);
      return const Pass();
    })
    ..add('sigmoid/saturates_and_never_overflows_at_extremes', (_) {
      _expectCloseTo(sigmoid(-710.0), 0.0, tol);
      _expectCloseTo(sigmoid(710.0), 1.0, tol);
      _expectCloseTo(sigmoid(1e9), 1.0, tol);
      _expectCloseTo(sigmoid(-1e9), 0.0, tol);
      return const Pass();
    })
    ..add('sigmoid/derivative_matches_reference_values', (_) {
      _expectCloseTo(sigmoidDerivative(0.0), 0.25, tol);
      _expectCloseTo(sigmoidDerivative(1.0), 0.19661193324148185, tol);
      return const Pass();
    })
    ..add('relu/is_piecewise_max_0_x', (_) {
      _expectCloseTo(relu(5.0), 5.0, tol);
      _expectCloseTo(relu(-3.0), 0.0, tol);
      _expectCloseTo(relu(0.0), 0.0, tol);
      return const Pass();
    })
    ..add('relu/derivative_is_1_for_positive_0_otherwise', (_) {
      _expectCloseTo(reluDerivative(5.0), 1.0, tol);
      _expectCloseTo(reluDerivative(-3.0), 0.0, tol);
      _expectCloseTo(reluDerivative(0.0), 0.0, tol);
      return const Pass();
    })
    ..add('leaky_relu/keeps_a_small_negative_slope', (_) {
      _expectCloseTo(leakyRelu(5.0), 5.0, tol);
      _expectCloseTo(leakyRelu(-3.0), -0.03, tol);
      _expectCloseTo(leakyRelu(0.0), 0.0, tol);
      return const Pass();
    })
    ..add('leaky_relu/derivative_is_1_for_positive_slope_otherwise', (_) {
      _expectCloseTo(leakyReluDerivative(5.0), 1.0, tol);
      _expectCloseTo(leakyReluDerivative(-3.0), 0.01, tol);
      _expectCloseTo(leakyReluDerivative(0.0), 0.01, tol);
      return const Pass();
    })
    ..add('tanh/matches_reference_values', (_) {
      _expectCloseTo(tanh(0.0), 0.0, tol);
      _expectCloseTo(tanh(1.0), 0.7615941559557649, tol);
      _expectCloseTo(tanh(-1.0), -0.7615941559557649, tol);
      return const Pass();
    })
    ..add('tanh/saturates_at_extremes', (_) {
      _expectCloseTo(tanh(50.0), 1.0, tol);
      _expectCloseTo(tanh(-50.0), -1.0, tol);
      return const Pass();
    })
    ..add('tanh/derivative_matches_reference_values', (_) {
      _expectCloseTo(tanhDerivative(0.0), 1.0, tol);
      _expectCloseTo(tanhDerivative(1.0), 0.41997434161402614, tol);
      return const Pass();
    })
    ..add('tanh/agrees_with_the_exponential_definition_on_a_sweep', (_) {
      for (var x = -6.0; x <= 6.0; x += 0.5) {
        final ex = math.exp(x), enx = math.exp(-x);
        final ref = (ex - enx) / (ex + enx);
        _expectCloseTo(tanh(x), ref, 1e-12);
      }
      return const Pass();
    })
    ..add('softplus/matches_reference_values', (_) {
      _expectCloseTo(softplus(0.0), 0.6931471805599453, tol);
      _expectCloseTo(softplus(1.0), 1.3132616875182228, tol);
      _expectCloseTo(softplus(-1.0), 0.31326168751822286, tol);
      return const Pass();
    })
    ..add('softplus/does_not_overflow_for_large_input', (_) {
      expect(softplus(1000.0)).toBeGreaterThan(999.0);
      expect(softplus(1000.0).isFinite).toBeTruthy();
      return const Pass();
    })
    ..add('softplus/derivative_equals_sigmoid', (_) {
      _expectCloseTo(softplusDerivative(0.0), 0.5, tol);
      _expectCloseTo(softplusDerivative(1.0), sigmoid(1.0), tol);
      _expectCloseTo(softplusDerivative(-1.0), sigmoid(-1.0), tol);
      return const Pass();
    })
    ..add('leaky_relu_slope/is_0_01', (_) {
      expect(leakyReluSlope).toBe(0.01);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
