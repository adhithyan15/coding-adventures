import 'dart:io';

import 'package:coding_adventures_feature_normalization/feature_normalization.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

const tolerance = 1e-9;

void _expectCloseTo(double actual, double expected, double tol) {
  expect((actual - expected).abs()).toBeLessThan(tol);
}

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

Future<void> main(List<String> args) async {
  final rows = <List<double>>[
    [1000.0, 3.0, 1.0],
    [1500.0, 4.0, 0.0],
    [2000.0, 5.0, 1.0],
  ];

  final suite = Suite()
    ..add(
        'shared_reference_vectors/standard_scaling_centers_and_scales_columns',
        (
      ctx,
    ) {
      final scaler = fitStandardScaler(rows);
      expect(scaler.means[0]).toEqual(1500.0);
      expect(scaler.means[1]).toEqual(4.0);
      final transformed = transformStandard(rows, scaler);
      _expectCloseTo(transformed[0][0], -1.224744871391589, tolerance);
      _expectCloseTo(transformed[1][0], 0.0, tolerance);
      _expectCloseTo(transformed[2][0], 1.224744871391589, tolerance);
      return const Pass();
    })
    ..add('shared_reference_vectors/min_max_scaling_maps_columns_to_unit_range',
        (
      ctx,
    ) {
      expect(transformMinMax(rows, fitMinMaxScaler(rows))).toEqual([
        [0.0, 0.0, 1.0],
        [0.5, 0.5, 0.0],
        [1.0, 1.0, 1.0],
      ]);
      return const Pass();
    })
    ..add('shared_reference_vectors/constant_columns_map_to_zero', (ctx) {
      final data = <List<double>>[
        [1.0, 7.0],
        [2.0, 7.0],
      ];
      expect(
        transformStandard(data, fitStandardScaler(data))[0][1],
      ).toEqual(0.0);
      expect(
        transformMinMax(data, fitMinMaxScaler(data))[0][1],
      ).toEqual(0.0);
      return const Pass();
    })
    ..add('validation_and_ownership/rejects_empty_and_ragged_matrices', (ctx) {
      _expectThrows<ArgumentError>(() => fitStandardScaler([]));
      _expectThrows<ArgumentError>(() => fitMinMaxScaler([<double>[]]));
      _expectThrows<ArgumentError>(
        () => fitStandardScaler([
          [1.0, 2.0],
          [3.0],
        ]),
      );
      return const Pass();
    })
    ..add('validation_and_ownership/rejects_mismatched_scaler_widths', (ctx) {
      _expectThrows<ArgumentError>(
        () => transformStandard(rows, StandardScaler([0.0], [1.0])),
      );
      _expectThrows<ArgumentError>(
        () => transformMinMax(rows, MinMaxScaler([0.0], [1.0])),
      );
      return const Pass();
    })
    ..add(
      'validation_and_ownership/does_not_mutate_inputs_or_expose_mutable_scaler_storage',
      (ctx) {
        final input = <List<double>>[
          [1.0, 2.0],
          [3.0, 4.0],
        ];
        final scaler = fitStandardScaler(input);
        transformStandard(input, scaler)[0][0] = 99.0;
        expect(input).toEqual([
          [1.0, 2.0],
          [3.0, 4.0],
        ]);
        _expectThrows<UnsupportedError>(() => scaler.means[0] = 99.0);
        return const Pass();
      },
    );

  exitCode = await runMain(suite, args);
}
