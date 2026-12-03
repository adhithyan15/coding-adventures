import 'dart:io';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_two_layer_network/coding_adventures_two_layer_network.dart';

Future<void> main(List<String> args) async {
  final inputs = [
    [0.0, 0.0],
    [0.0, 1.0],
    [1.0, 0.0],
    [1.0, 1.0],
  ];
  final targets = [
    [0.0],
    [1.0],
    [1.0],
    [0.0],
  ];

  final suite = Suite()
    ..add('forward/exposes-hidden-activations', (_) {
      final pass = forward(inputs, xorWarmStartParameters());

      expect(pass.hiddenActivations.length).toBe(4);
      expect(pass.hiddenActivations.first.length).toBe(2);
      expect(pass.predictions[1][0]).toBeGreaterThan(0.7);
      expect(pass.predictions[0][0]).toBeLessThan(0.3);
      return const Pass();
    })
    ..add('training/step-exposes-both-layer-gradients', (_) {
      final step = trainOneEpoch(
        inputs,
        targets,
        xorWarmStartParameters(),
        0.5,
      );

      expect(step.inputToHiddenWeightGradients.length).toBe(2);
      expect(step.inputToHiddenWeightGradients.first.length).toBe(2);
      expect(step.hiddenToOutputWeightGradients.length).toBe(2);
      expect(step.hiddenToOutputWeightGradients.first.length).toBe(1);
      return const Pass();
    })
    ..add('training/hidden-layer-teaching-examples-run-one-step', (_) {
      final cases = [
        _ExampleCase(
            'XNOR',
            inputs,
            [
              [1.0],
              [0.0],
              [0.0],
              [1.0],
            ],
            3),
        _ExampleCase(
          'absolute value',
          [
            [-1.0],
            [-0.5],
            [0.0],
            [0.5],
            [1.0],
          ],
          [
            [1.0],
            [0.5],
            [0.0],
            [0.5],
            [1.0],
          ],
          4,
        ),
        _ExampleCase(
          'piecewise pricing',
          [
            [0.1],
            [0.3],
            [0.5],
            [0.7],
            [0.9],
          ],
          [
            [0.12],
            [0.25],
            [0.55],
            [0.88],
            [0.88],
          ],
          4,
        ),
        _ExampleCase(
          'circle classifier',
          [
            [0.0, 0.0],
            [0.5, 0.0],
            [1.0, 1.0],
            [-0.5, 0.5],
            [-1.0, 0.0],
          ],
          [
            [1.0],
            [1.0],
            [0.0],
            [1.0],
            [0.0],
          ],
          5,
        ),
        _ExampleCase(
          'two moons',
          [
            [1.0, 0.0],
            [0.0, 0.5],
            [0.5, 0.85],
            [0.5, -0.35],
            [-1.0, 0.0],
            [2.0, 0.5],
          ],
          [
            [0.0],
            [1.0],
            [0.0],
            [1.0],
            [0.0],
            [1.0],
          ],
          5,
        ),
        _ExampleCase(
          'interaction features',
          [
            [0.2, 0.25, 0.0],
            [0.6, 0.5, 1.0],
            [1.0, 0.75, 1.0],
            [1.0, 1.0, 0.0],
          ],
          [
            [0.08],
            [0.72],
            [0.96],
            [0.76],
          ],
          5,
        ),
      ];

      for (final example in cases) {
        final step = trainOneEpoch(
          example.inputs,
          example.targets,
          _sampleParameters(example.inputs.first.length, example.hiddenCount),
          0.4,
        );

        expect(step.loss).toBeGreaterThanOrEqual(0.0);
        expect(step.inputToHiddenWeightGradients.length)
            .toBe(example.inputs.first.length);
        expect(step.hiddenToOutputWeightGradients.length)
            .toBe(example.hiddenCount);
      }
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}

Parameters _sampleParameters(int inputCount, int hiddenCount) => Parameters(
      inputToHiddenWeights: List.generate(
        inputCount,
        (feature) => List.generate(
          hiddenCount,
          (hidden) => 0.17 * (feature + 1) - 0.11 * (hidden + 1),
        ),
      ),
      hiddenBiases: List.generate(hiddenCount, (hidden) => 0.05 * (hidden - 1)),
      hiddenToOutputWeights: List.generate(
        hiddenCount,
        (hidden) => [0.13 * (hidden + 1) - 0.25],
      ),
      outputBiases: [0.02],
    );

class _ExampleCase {
  _ExampleCase(this.name, this.inputs, this.targets, this.hiddenCount);

  final String name;
  final Matrix inputs;
  final Matrix targets;
  final int hiddenCount;
}
