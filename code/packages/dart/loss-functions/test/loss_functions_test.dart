import 'dart:io';

import 'package:coding_adventures_loss_functions/loss_functions.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

const tolerance = 1e-9;

void expectCloseTo(double actual, double expected) {
  expect((actual - expected).abs()).toBeLessThanOrEqual(tolerance);
}

Future<void> main(List<String> args) async {
  final yTrue = [1.0, 0.0, 0.0];
  final yPred = [0.9, 0.1, 0.2];

  final suite = Suite()
    ..add('shared-parity-vectors/regression-losses-match-ml01', (ctx) {
      expectCloseTo(mse(yTrue, yPred), 0.02);
      expectCloseTo(mae(yTrue, yPred), 0.1333333333);
      return const Pass();
    })
    ..add('shared-parity-vectors/cross-entropy-losses-match-ml01', (ctx) {
      expectCloseTo(bce([1.0, 0.0, 1.0], [0.9, 0.1, 0.8]), 0.1446215275);
      expectCloseTo(cce([1.0, 0.0, 0.0], [0.8, 0.1, 0.1]), 0.07438118377140324);
      expectCloseTo(
        binaryCrossEntropy([1.0, 0.0], [0.9, 0.1]),
        bce([1.0, 0.0], [0.9, 0.1]),
      );
      expectCloseTo(
        categoricalCrossEntropy([1.0, 0.0], [0.9, 0.1]),
        cce([1.0, 0.0], [0.9, 0.1]),
      );
      return const Pass();
    })
    ..add('derivatives/mse-and-mae-analytical-vectors', (ctx) {
      final mseGrad = mseDerivative(yTrue, yPred);
      expect(mseGrad).toBeInstanceOf<List<double>>();
      expectCloseTo(mseGrad[0], -0.0666666667);
      expectCloseTo(mseGrad[1], 0.0666666667);
      expectCloseTo(mseGrad[2], 0.1333333333);
      expect(maeDerivative(yTrue, yPred)).toEqual([-1 / 3, 1 / 3, 1 / 3]);
      return const Pass();
    })
    ..add('derivatives/cross-entropy-clamping', (ctx) {
      final bceGradient = bceDerivative([1.0, 0.0, 1.0], [0.9, 0.1, 0.8]);
      expectCloseTo(bceGradient[0], -0.3703703704);
      expectCloseTo(bceGradient[1], 0.3703703704);
      expectCloseTo(bceGradient[2], -0.4166666667);
      final cceGradient = cceDerivative([1.0, 0.0, 0.0], [0.8, 0.1, 0.1]);
      expectCloseTo(cceGradient[0], -0.4166666667);
      expect(cceGradient[1] == 0.0).toBeTruthy();
      expect(cceGradient[2] == 0.0).toBeTruthy();
      expect(bce([1.0, 0.0], [0.0, 1.0]).isFinite).toBeTruthy();
      expect(cce([1.0, 0.0], [0.0, 1.0]).isFinite).toBeTruthy();
      return const Pass();
    })
    ..add('validation-and-purity/rejects-empty-and-mismatched', (ctx) {
      for (final loss in [mse, mae, bce, cce]) {
        expect(() => loss([], [])).toThrow(ArgumentError);
        expect(() => loss([1.0], [1.0, 2.0])).toThrow(ArgumentError);
      }
      for (final derivative in [
        mseDerivative,
        maeDerivative,
        bceDerivative,
        cceDerivative,
      ]) {
        expect(() => derivative([], [])).toThrow(ArgumentError);
        expect(() => derivative([1.0], [1.0, 2.0])).toThrow(ArgumentError);
      }
      return const Pass();
    })
    ..add('validation-and-purity/does-not-mutate-inputs', (ctx) {
      final truth = [1.0, 0.0];
      final predictions = [0.9, 0.1];
      final first = mseDerivative(truth, predictions);
      final second = mseDerivative(truth, predictions);
      first[0] = 99.0;
      expectCloseTo(second[0], -0.1);
      expect(truth).toEqual([1.0, 0.0]);
      expect(predictions).toEqual([0.9, 0.1]);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
