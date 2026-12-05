import 'dart:io';
import 'dart:math' as math;

import 'package:coding_adventures_matrix/matrix.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

void _expectThrows<E extends Object>(void Function() fn) {
  try {
    fn();
  } on E {
    return;
  }
  throw BootstrapAssertionError('expected $E to be thrown');
}

Future<void> main(List<String> args) async {
  final a = Matrix([
    [1, 2],
    [3, 4],
  ]);
  final b = Matrix([
    [5, 6],
    [7, 8],
  ]);
  final matrix = Matrix([
    [1, 2, 3],
    [4, 5, 6],
  ]);

  final suite = Suite()
    // =========================================================================
    // Construction
    // =========================================================================
    ..add('construction/normalizes-scalar-vector-and-grid-inputs', (ctx) {
      expect(Matrix(5).data).toEqual([
        [5.0],
      ]);
      expect(Matrix([1, 2, 3]).data).toEqual([
        [1.0, 2.0, 3.0],
      ]);
      expect(
        Matrix([
          [1, 2],
          [3, 4],
        ]).data,
      ).toEqual([
        [1.0, 2.0],
        [3.0, 4.0],
      ]);
      return const Pass();
    })
    ..add('construction/rejects-empty-ragged-and-unsupported-inputs', (ctx) {
      _expectThrows<ArgumentError>(() => Matrix([]));
      _expectThrows<ArgumentError>(() => Matrix([<num>[]]));
      _expectThrows<ArgumentError>(
        () => Matrix([
          [1, 2],
          [3],
        ]),
      );
      _expectThrows<ArgumentError>(() => Matrix('not numeric'));
      return const Pass();
    })
    ..add('construction/deep-copies-inputs-and-exposes-immutable-data', (ctx) {
      final input = <List<double>>[
        [1.0, 2.0],
      ];
      final m = Matrix(input);
      input[0][0] = 99.0;
      expect(m.get(0, 0)).toBe(1.0);
      _expectThrows<UnsupportedError>(() => m.data.add([3.0]));
      _expectThrows<UnsupportedError>(() => m.data[0][0] = 99.0);
      return const Pass();
    })
    ..add('construction/factories-validate-dimensions', (ctx) {
      expect(Matrix.zeros(2, 3).data).toEqual([
        [0.0, 0.0, 0.0],
        [0.0, 0.0, 0.0],
      ]);
      expect(Matrix.identity(3).data).toEqual([
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
      ]);
      expect(Matrix.fromDiagonal([2, 3]).data).toEqual([
        [2.0, 0.0],
        [0.0, 3.0],
      ]);
      _expectThrows<ArgumentError>(() => Matrix.zeros(0, 2));
      _expectThrows<ArgumentError>(() => Matrix.identity(0));
      _expectThrows<ArgumentError>(() => Matrix.fromDiagonal([]));
      return const Pass();
    })
    // =========================================================================
    // Base arithmetic
    // =========================================================================
    ..add('base-arithmetic/adds-and-subtracts-matrices-and-scalars', (ctx) {
      expect((a + b).data).toEqual([
        [6.0, 8.0],
        [10.0, 12.0],
      ]);
      expect((b - a).data).toEqual([
        [4.0, 4.0],
        [4.0, 4.0],
      ]);
      expect((a + 2).data).toEqual([
        [3.0, 4.0],
        [5.0, 6.0],
      ]);
      expect((a - 1).data).toEqual([
        [0.0, 1.0],
        [2.0, 3.0],
      ]);
      _expectThrows<ArgumentError>(() => a + Matrix([1]));
      _expectThrows<ArgumentError>(() => a + 'bad');
      return const Pass();
    })
    ..add('base-arithmetic/scales-transposes-and-multiplies-matrices', (ctx) {
      expect((a * 2).data).toEqual([
        [2.0, 4.0],
        [6.0, 8.0],
      ]);
      expect(a.scale(0.5).data).toEqual([
        [0.5, 1.0],
        [1.5, 2.0],
      ]);
      expect(a.transpose().data).toEqual([
        [1.0, 3.0],
        [2.0, 4.0],
      ]);
      expect(a.dot(b).data).toEqual([
        [19.0, 22.0],
        [43.0, 50.0],
      ]);
      _expectThrows<ArgumentError>(() => Matrix([1, 2]).dot(Matrix([1, 2])));
      return const Pass();
    })
    // =========================================================================
    // Extensions
    // =========================================================================
    ..add('extensions/access-and-replacement-stay-immutable', (ctx) {
      expect(matrix.get(1, 2)).toBe(6.0);
      final replaced = matrix.set(0, 0, 99);
      expect(replaced.get(0, 0)).toBe(99.0);
      expect(matrix.get(0, 0)).toBe(1.0);
      _expectThrows<RangeError>(() => matrix.get(-1, 0));
      _expectThrows<RangeError>(() => matrix.set(2, 0, 1));
      return const Pass();
    })
    ..add('extensions/reductions-match-shared-vectors', (ctx) {
      final square = Matrix([
        [1, 2],
        [3, 4],
      ]);
      expect(square.sum()).toBe(10.0);
      expect(square.mean()).toBe(2.5);
      expect(square.sumRows().data).toEqual([
        [3.0],
        [7.0],
      ]);
      expect(square.sumCols().data).toEqual([
        [4.0, 6.0],
      ]);
      expect(square.min()).toBe(1.0);
      expect(square.max()).toBe(4.0);
      expect(square.argmin() == const MatrixIndex(0, 0)).toBeTruthy();
      expect(square.argmax() == const MatrixIndex(1, 1)).toBeTruthy();
      return const Pass();
    })
    ..add('extensions/element-wise-math-preserves-shape', (ctx) {
      final values = Matrix([
        [1, 4],
        [9, 16],
      ]);
      expect(values.map((value) => value + 1).data).toEqual([
        [2.0, 5.0],
        [10.0, 17.0],
      ]);
      expect(values.sqrt().data).toEqual([
        [1.0, 2.0],
        [3.0, 4.0],
      ]);
      expect(
        Matrix([
          [-1, 2],
          [-3, 4],
        ]).abs().data,
      ).toEqual([
        [1.0, 2.0],
        [3.0, 4.0],
      ]);
      expect(
        Matrix([
          [1, 2],
          [3, 4],
        ]).pow(2).data,
      ).toEqual([
        [1.0, 4.0],
        [9.0, 16.0],
      ]);
      _expectThrows<ArgumentError>(
        () => Matrix([
          [-1],
        ]).sqrt(),
      );
      return const Pass();
    })
    ..add('extensions/shape-operations-use-row-major-order', (ctx) {
      expect(matrix.flatten().data).toEqual([
        [1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
      ]);
      expect(matrix.reshape(3, 2).data).toEqual([
        [1.0, 2.0],
        [3.0, 4.0],
        [5.0, 6.0],
      ]);
      expect(matrix.row(1).data).toEqual([
        [4.0, 5.0, 6.0],
      ]);
      expect(matrix.col(1).data).toEqual([
        [2.0],
        [5.0],
      ]);
      expect(matrix.slice(0, 2, 1, 3).data).toEqual([
        [2.0, 3.0],
        [5.0, 6.0],
      ]);
      _expectThrows<ArgumentError>(() => matrix.reshape(4, 2));
      _expectThrows<ArgumentError>(() => matrix.slice(1, 1, 0, 1));
      _expectThrows<RangeError>(() => matrix.slice(-1, 1, 0, 1));
      return const Pass();
    })
    ..add('extensions/exact-and-tolerant-comparisons-follow-ml03', (ctx) {
      final same = Matrix([
        [1, 2, 3],
        [4, 5, 6],
      ]);
      expect(matrix.equals(same)).toBeTruthy();
      expect(matrix == same).toBeTruthy();
      expect(
        matrix.close(
          Matrix([
            [1, 2, 3],
            [4, 5, 6.0000000001],
          ]),
        ),
      ).toBeTruthy();
      expect(
        matrix.close(
          Matrix([
            [1, 2, 3],
            [4, 5, 6.1],
          ]),
        ),
      ).toBeFalsy();
      expect(matrix.close(same, tolerance: -1)).toBeFalsy();
      expect(
        Matrix([
          [double.nan],
        ]).close(
          Matrix([
            [double.nan],
          ]),
        ),
      ).toBeFalsy();
      expect(
        Matrix([
          [double.infinity],
        ]).close(
          Matrix([
            [double.infinity],
          ]),
        ),
      ).toBeTruthy();
      expect(
        Matrix([
          [double.infinity],
        ]).close(
          Matrix([
            [double.negativeInfinity],
          ]),
        ),
      ).toBeFalsy();
      expect(
        Matrix.identity(2)
            .dot(
              Matrix([
                [2, 3],
                [4, 5],
              ]),
            )
            .data,
      ).toEqual([
        [2.0, 3.0],
        [4.0, 5.0],
      ]);
      expect(
        Matrix([
          [1, 4],
          [9, 16],
        ]).sqrt().pow(2).close(
              Matrix([
                [1, 4],
                [9, 16],
              ]),
            ),
      ).toBeTruthy();
      expect(math.sqrt(matrix.get(0, 0))).toBe(1.0);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
