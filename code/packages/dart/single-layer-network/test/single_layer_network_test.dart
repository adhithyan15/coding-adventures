import 'dart:io';

import 'package:coding_adventures_single_layer_network/coding_adventures_single_layer_network.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectClose(num actual, num expected, num tolerance) {
  final diff = actual - expected;
  expect(!diff.isNaN && diff.abs() <= tolerance).toBeTruthy();
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('training/one_epoch_exposes_matrix_gradients', (ctx) {
      final step = trainOneEpochWithMatrices(
        [
          [1.0, 2.0],
        ],
        [
          [3.0, 5.0],
        ],
        [
          [0.0, 0.0],
          [0.0, 0.0],
        ],
        [0.0, 0.0],
        0.1,
      );

      _expectClose(step.weightGradients[0][0], -3.0, 1e-6);
      _expectClose(step.weightGradients[1][1], -10.0, 1e-6);
      _expectClose(step.nextWeights[0][0], 0.3, 1e-6);
      _expectClose(step.nextWeights[1][1], 1.0, 1e-6);
      return const Pass();
    })
    ..add('training/fit_learns_m_inputs_to_n_outputs', (ctx) {
      final model = SingleLayerNetwork(3, 2);
      final history = model.fit(
        [
          [0.0, 0.0, 1.0],
          [1.0, 2.0, 1.0],
          [2.0, 1.0, 1.0],
        ],
        [
          [1.0, -1.0],
          [3.0, 2.0],
          [4.0, 1.0],
        ],
        learningRate: 0.05,
        epochs: 500,
      );
      expect(history.last.loss).toBeLessThan(history.first.loss);
      expect(
        model
            .predict([
              [1.0, 1.0, 1.0],
            ])
            .first
            .length,
      ).toEqual(2);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
