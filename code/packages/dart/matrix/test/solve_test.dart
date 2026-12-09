import 'dart:io';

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

void _expectClose(double actual, double expected, double tol) {
  expect((actual - expected).abs() <= tol).toBeTruthy();
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    // =========================================================================
    // solve: mirrors of the reference integration tests
    // =========================================================================
    ..add('solve/identity-returns-b-unchanged', (ctx) {
      final x = Matrix.identity(3).solve([1.0, 2.0, 3.0]);
      _expectClose(x[0], 1.0, 1e-12);
      _expectClose(x[1], 2.0, 1e-12);
      _expectClose(x[2], 3.0, 1e-12);
      return const Pass();
    })
    ..add('solve/diagonal-divides-each-entry', (ctx) {
      final x = Matrix.fromDiagonal([2.0, 4.0, 5.0]).solve([10.0, 20.0, 25.0]);
      _expectClose(x[0], 5.0, 1e-9);
      _expectClose(x[1], 5.0, 1e-9);
      _expectClose(x[2], 5.0, 1e-9);
      return const Pass();
    })
    ..add('solve/hand-verified-3x3-system', (ctx) {
      // x + y + z = 6, 2y + 5z = -4, 2x + 5y - z = 27 -> (5, 3, -2).
      final a = Matrix([
        [1.0, 1.0, 1.0],
        [0.0, 2.0, 5.0],
        [2.0, 5.0, -1.0],
      ]);
      final x = a.solve([6.0, -4.0, 27.0]);
      _expectClose(x[0], 5.0, 1e-9);
      _expectClose(x[1], 3.0, 1e-9);
      _expectClose(x[2], -2.0, 1e-9);
      return const Pass();
    })
    ..add('solve/round-trip-a-dot-x-equals-b', (ctx) {
      final a = Matrix([
        [4.0, 3.0, 0.0, 1.0],
        [2.0, -1.0, 5.0, 0.0],
        [1.0, 2.0, 3.0, 4.0],
        [0.0, 5.0, -2.0, 1.0],
      ]);
      final b = [10.0, -3.0, 22.0, 7.0];
      final x = a.solve(b);
      final xCol = Matrix([
        for (final v in x) [v],
      ]);
      final recovered = a.dot(xCol);
      for (var i = 0; i < 4; i++) {
        _expectClose(recovered.get(i, 0), b[i], 1e-6);
      }
      return const Pass();
    })
    ..add('solve/rejects-non-square', (ctx) {
      final a = Matrix([
        [1.0, 2.0, 3.0],
        [4.0, 5.0, 6.0],
      ]);
      try {
        a.solve([1.0, 2.0]);
        throw BootstrapAssertionError('expected ArgumentError');
      } on ArgumentError catch (e) {
        expect(e.message.contains('square')).toBeTruthy();
      }
      return const Pass();
    })
    ..add('solve/rejects-mismatched-b-length', (ctx) {
      try {
        Matrix.identity(3).solve([1.0, 2.0]);
        throw BootstrapAssertionError('expected ArgumentError');
      } on ArgumentError catch (e) {
        // Distinct from the non-square error class.
        expect(e.message.contains('square')).toBeFalsy();
      }
      return const Pass();
    })
    ..add('solve/rejects-zero-row-as-singular', (ctx) {
      final a = Matrix([
        [0.0, 0.0],
        [1.0, 1.0],
      ]);
      try {
        a.solve([1.0, 2.0]);
        throw BootstrapAssertionError('expected StateError');
      } on StateError catch (e) {
        expect(e.message.contains('singular')).toBeTruthy();
      }
      return const Pass();
    })
    ..add('solve/rejects-identical-rows-as-singular', (ctx) {
      final a = Matrix([
        [1.0, 2.0],
        [1.0, 2.0],
      ]);
      _expectThrows<StateError>(() => a.solve([3.0, 3.0]));
      return const Pass();
    })
    ..add('solve/rejects-proportional-rows-as-singular', (ctx) {
      final a = Matrix([
        [1.0, 2.0],
        [2.0, 4.0],
      ]);
      _expectThrows<StateError>(() => a.solve([3.0, 6.0]));
      return const Pass();
    })
    ..add('solve/partial-pivoting-recovers-accurate-answer', (ctx) {
      // Row 0 has a tiny pivot (1e-12); without swapping, the
      // elimination divides by near-zero. Exact answer: x = 1, y = 1.
      final a = Matrix([
        [1e-12, 1.0],
        [1.0, 1.0],
      ]);
      final x = a.solve([1.0, 2.0]);
      _expectClose(x[0], 1.0, 1e-6);
      _expectClose(x[1], 1.0, 1e-6);
      return const Pass();
    })
    ..add('solve/does-not-throw-unexpectedly-on-nan-or-inf', (ctx) {
      final a = Matrix([
        [double.nan, 1.0],
        [1.0, 1.0],
      ]);
      try {
        a.solve([1.0, 2.0]);
      } on StateError {
        // Ok(NaN...) or Err both acceptable; anything else is a bug.
      }
      final b = Matrix([
        [double.infinity, 1.0],
        [1.0, 1.0],
      ]);
      try {
        b.solve([1.0, 2.0]);
      } on StateError {
        // Same deal.
      }
      return const Pass();
    })
    ..add('solve/zero-size-is-unrepresentable', (ctx) {
      // The reference returns an empty vector for 0x0; this lane
      // cannot construct one (Matrix rejects empty input), so the
      // empty arm is documented dead in solve() and this pins the
      // constructor boundary instead.
      _expectThrows<ArgumentError>(() => Matrix([]));
      return const Pass();
    })
    // =========================================================================
    // solve: edge cases
    // =========================================================================
    ..add('solve/error-texts-match-reference-exactly', (ctx) {
      try {
        Matrix([
          [1.0, 2.0, 3.0],
          [4.0, 5.0, 6.0],
        ]).solve([1.0, 2.0]);
        throw BootstrapAssertionError('expected ArgumentError');
      } on ArgumentError catch (e) {
        expect(e.message).toBe('solve requires a square matrix, got 2x3');
      }
      try {
        Matrix.identity(3).solve([1.0, 2.0]);
        throw BootstrapAssertionError('expected ArgumentError');
      } on ArgumentError catch (e) {
        expect(e.message).toBe('solve: b has 2 entries, matrix has 3 rows');
      }
      try {
        Matrix([
          [0.0, 0.0],
          [0.0, 0.0],
        ]).solve([1.0, 2.0]);
        throw BootstrapAssertionError('expected StateError');
      } on StateError catch (e) {
        expect(e.message).toBe(
            'matrix is singular (or numerically indistinguishable from singular)');
      }
      return const Pass();
    })
    ..add('solve/does-not-mutate-inputs', (ctx) {
      final a = Matrix([
        [4.0, 3.0],
        [2.0, -1.0],
      ]);
      final b = [10.0, -3.0];
      a.solve(b);
      expect(a.data).toEqual([
        [4.0, 3.0],
        [2.0, -1.0],
      ]);
      expect(b).toEqual([10.0, -3.0]);
      return const Pass();
    })
    ..add('solve/1x1-divides', (ctx) {
      expect(Matrix([
        [4.0]
      ]).solve([10.0])).toEqual([2.5]);
      _expectThrows<StateError>(() => Matrix([
            [0.0]
          ]).solve([1.0]));
      return const Pass();
    })
    ..add('solve/pivot-ties-take-last-max', (ctx) {
      // Identity columns tie at every step; last-max selection
      // must still solve exactly (matches max_by semantics).
      final x = Matrix.identity(4).solve([1.0, 2.0, 3.0, 4.0]);
      expect(x).toEqual([1.0, 2.0, 3.0, 4.0]);
      return const Pass();
    })
    ..add('solve/singular-epsilon-boundary', (ctx) {
      // Pivot 1e-11 < 1e-10 epsilon: singular.
      _expectThrows<StateError>(() => Matrix([
            [1e-11, 0.0],
            [0.0, 1.0],
          ]).solve([1.0, 1.0]));
      // Pivot exactly at epsilon: not singular.
      final x = Matrix([
        [1e-10, 0.0],
        [0.0, 1.0],
      ]).solve([2e-10, 3.0]);
      _expectClose(x[0], 2.0, 1e-9);
      _expectClose(x[1], 3.0, 1e-9);
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
