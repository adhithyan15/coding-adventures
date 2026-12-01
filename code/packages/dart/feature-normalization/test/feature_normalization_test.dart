import 'dart:io';

import 'package:coding_adventures_feature_normalization/feature_normalization.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

const int precisionDigits = 9;

Future<void> main(List<String> args) async {
  final rows = <List<double>>[
    [1000.0, 3.0, 1.0],
    [1500.0, 4.0, 0.0],
    [2000.0, 5.0, 1.0],
  ];

  final suite = Suite()
    ..add('shared-reference/standard-scaling-centers-and-scales-columns', (_) {
      final scaler = fitStandardScaler(rows);
      expect(scaler.means[0]).toBe(1500.0);
      expect(scaler.means[1]).toBe(4.0);
      final transformed = transformStandard(rows, scaler);
      expect(transformed[0][0])
          .toBeCloseTo(-1.224744871391589, precisionDigits);
      expect(transformed[1][0]).toBeCloseTo(0.0, precisionDigits);
      expect(transformed[2][0]).toBeCloseTo(1.224744871391589, precisionDigits);
      return const Pass();
    })
    ..add('shared-reference/min-max-scaling-maps-columns-to-unit-range', (_) {
      expect(transformMinMax(rows, fitMinMaxScaler(rows))).toEqual([
        [0.0, 0.0, 1.0],
        [0.5, 0.5, 0.0],
        [1.0, 1.0, 1.0],
      ]);
      return const Pass();
    })
    ..add('shared-reference/constant-columns-map-to-zero', (_) {
      final data = <List<double>>[
        [1.0, 7.0],
        [2.0, 7.0],
      ];
      expect(transformStandard(data, fitStandardScaler(data))[0][1]).toBe(0.0);
      expect(transformMinMax(data, fitMinMaxScaler(data))[0][1]).toBe(0.0);
      return const Pass();
    })
    ..add('validation/rejects-empty-and-ragged-matrices', (_) {
      expect(() => fitStandardScaler([])).toThrow(ArgumentError);
      expect(() => fitMinMaxScaler([<double>[]])).toThrow(ArgumentError);
      expect(
        () => fitStandardScaler([
          [1.0, 2.0],
          [3.0],
        ]),
      ).toThrow(ArgumentError);
      return const Pass();
    })
    ..add('validation/rejects-mismatched-scaler-widths', (_) {
      expect(
        () => transformStandard(rows, StandardScaler([0.0], [1.0])),
      ).toThrow(ArgumentError);
      expect(
        () => transformMinMax(rows, MinMaxScaler([0.0], [1.0])),
      ).toThrow(ArgumentError);
      return const Pass();
    })
    ..add('validation/does-not-mutate-inputs-or-expose-mutable-storage', (_) {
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
      expect(() => scaler.means[0] = 99.0).toThrow(UnsupportedError);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
