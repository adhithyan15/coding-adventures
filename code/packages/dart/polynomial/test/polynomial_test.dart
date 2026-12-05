import 'dart:io';

import 'package:coding_adventures_polynomial/coding_adventures_polynomial.dart';
import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';

/// Helper to check deep list equality within 1e-10 tolerance.
void expectPoly(Polynomial actual, List<num> expected) {
  expect(actual.length).toEqual(expected.length);
  for (int i = 0; i < expected.length; i++) {
    final diff = actual[i] - expected[i];
    expect(!diff.isNaN && diff.abs() <= 1e-10).toBeTruthy();
  }
}

void _expectClose(num actual, num expected, num tolerance) {
  final diff = actual - expected;
  expect(!diff.isNaN && diff.abs() <= tolerance).toBeTruthy();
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
  final suite = Suite()
    // =========================================================================
    // normalize
    // =========================================================================
    ..add('normalize/strips_trailing_zeros', (ctx) {
      expectPoly(normalize([1, 0, 0]), [1]);
      expectPoly(normalize([0]), []);
      expectPoly(normalize([0, 0, 0]), []);
      return const Pass();
    })
    ..add('normalize/returns_empty_list_for_zero_polynomial', (ctx) {
      expect(normalize([]).isEmpty).toBeTruthy();
      expect(normalize([0]).isEmpty).toBeTruthy();
      return const Pass();
    })
    ..add('normalize/leaves_already_normalized_unchanged', (ctx) {
      expectPoly(normalize([1, 2, 3]), [1, 2, 3]);
      expectPoly(normalize([7]), [7]);
      return const Pass();
    })
    ..add('normalize/strips_only_trailing_zeros_not_leading_zeros', (ctx) {
      expectPoly(normalize([0, 1]), [0, 1]);
      expectPoly(normalize([0, 0, 3]), [0, 0, 3]);
      return const Pass();
    })
    // =========================================================================
    // degree
    // =========================================================================
    ..add('polynomialDegree/zero_polynomial_is_minus_one', (ctx) {
      expect(polynomialDegree([])).toEqual(-1);
      expect(polynomialDegree([0])).toEqual(-1);
      expect(polynomialDegree([0, 0, 0])).toEqual(-1);
      return const Pass();
    })
    ..add('polynomialDegree/constant_polynomial_is_zero', (ctx) {
      expect(polynomialDegree([7])).toEqual(0);
      expect(polynomialDegree([1])).toEqual(0);
      return const Pass();
    })
    ..add('polynomialDegree/linear_polynomial_is_one', (ctx) {
      expect(polynomialDegree([0, 5])).toEqual(1);
      expect(polynomialDegree([3, 2])).toEqual(1);
      return const Pass();
    })
    ..add('polynomialDegree/highest_nonzero_at_index_2', (ctx) {
      expect(polynomialDegree([3, 0, 2])).toEqual(2);
      return const Pass();
    })
    ..add('polynomialDegree/ignores_trailing_zeros', (ctx) {
      expect(polynomialDegree([3, 0, 2, 0, 0])).toEqual(2);
      return const Pass();
    })
    // =========================================================================
    // zero and one
    // =========================================================================
    ..add('zero_and_one/zero_returns_empty_list', (ctx) {
      expect(polynomialZero().isEmpty).toBeTruthy();
      return const Pass();
    })
    ..add('zero_and_one/one_returns_one', (ctx) {
      expectPoly(polynomialOne(), [1]);
      return const Pass();
    })
    ..add('zero_and_one/add_zero_identity', (ctx) {
      final p = [3, 1, 2];
      expectPoly(polynomialAdd(polynomialZero(), p), p);
      expectPoly(polynomialAdd(p, polynomialZero()), p);
      return const Pass();
    })
    ..add('zero_and_one/multiply_one_identity', (ctx) {
      final p = [3, 1, 2];
      expectPoly(polynomialMultiply(polynomialOne(), p), p);
      expectPoly(polynomialMultiply(p, polynomialOne()), p);
      return const Pass();
    })
    // =========================================================================
    // add
    // =========================================================================
    ..add('polynomialAdd/basic_add', (ctx) {
      expectPoly(polynomialAdd([1, 2, 3], [4, 5]), [5, 7, 3]);
      return const Pass();
    })
    ..add('polynomialAdd/with_zero_polynomial', (ctx) {
      expectPoly(polynomialAdd([1, 2], []), [1, 2]);
      expectPoly(polynomialAdd([], [3, 4, 5]), [3, 4, 5]);
      return const Pass();
    })
    ..add('polynomialAdd/trailing_zeros_normalizes', (ctx) {
      expectPoly(polynomialAdd([1, 2, 3], [-1, -2, -3]), []);
      return const Pass();
    })
    ..add('polynomialAdd/commutative', (ctx) {
      final a = [1, 2, 3];
      final b = [4, 5];
      expectPoly(polynomialAdd(a, b), polynomialAdd(b, a));
      return const Pass();
    })
    ..add('polynomialAdd/associative', (ctx) {
      final a = [1, 2];
      final b = [3, 4, 5];
      final c = [6];
      expectPoly(
        polynomialAdd(polynomialAdd(a, b), c),
        polynomialAdd(a, polynomialAdd(b, c)),
      );
      return const Pass();
    })
    // =========================================================================
    // subtract
    // =========================================================================
    ..add('polynomialSubtract/basic_subtract', (ctx) {
      expectPoly(polynomialSubtract([5, 7, 3], [1, 2, 3]), [4, 5]);
      return const Pass();
    })
    ..add('polynomialSubtract/from_itself_gives_zero', (ctx) {
      final p = [3, 1, 4, 1];
      expectPoly(polynomialSubtract(p, p), []);
      return const Pass();
    })
    ..add('polynomialSubtract/zero_polynomial', (ctx) {
      expectPoly(polynomialSubtract([1, 2, 3], []), [1, 2, 3]);
      return const Pass();
    })
    ..add('polynomialSubtract/from_zero_gives_negation', (ctx) {
      expectPoly(polynomialSubtract([], [1, 2, 3]), [-1, -2, -3]);
      return const Pass();
    })
    // =========================================================================
    // multiply
    // =========================================================================
    ..add('polynomialMultiply/basic_multiply', (ctx) {
      expectPoly(polynomialMultiply([1, 2], [3, 4]), [3, 10, 8]);
      return const Pass();
    })
    ..add('polynomialMultiply/by_zero_gives_zero', (ctx) {
      expectPoly(polynomialMultiply([1, 2, 3], []), []);
      expectPoly(polynomialMultiply([], [4, 5]), []);
      return const Pass();
    })
    ..add('polynomialMultiply/by_one_is_identity', (ctx) {
      expectPoly(polynomialMultiply([1, 2, 3], [1]), [1, 2, 3]);
      expectPoly(polynomialMultiply([1], [1, 2, 3]), [1, 2, 3]);
      return const Pass();
    })
    ..add('polynomialMultiply/constants', (ctx) {
      expectPoly(polynomialMultiply([3], [4]), [12]);
      return const Pass();
    })
    ..add('polynomialMultiply/commutative', (ctx) {
      final a = [1, 2, 3];
      final b = [4, 5];
      expectPoly(polynomialMultiply(a, b), polynomialMultiply(b, a));
      return const Pass();
    })
    ..add('polynomialMultiply/associative', (ctx) {
      final a = [1, 2];
      final b = [3, 4];
      final c = [5, 6];
      expectPoly(
        polynomialMultiply(polynomialMultiply(a, b), c),
        polynomialMultiply(a, polynomialMultiply(b, c)),
      );
      return const Pass();
    })
    ..add('polynomialMultiply/distributes_over_add', (ctx) {
      final a = [1, 2];
      final b = [3, 4];
      final c = [5, 6];
      expectPoly(
        polynomialMultiply(a, polynomialAdd(b, c)),
        polynomialAdd(polynomialMultiply(a, b), polynomialMultiply(a, c)),
      );
      return const Pass();
    })
    ..add('polynomialMultiply/degree_sum', (ctx) {
      final a = [1, 0, 1];
      final b = [1, 1];
      final product = polynomialMultiply(a, b);
      expect(
        polynomialDegree(product),
      ).toEqual(polynomialDegree(a) + polynomialDegree(b));
      return const Pass();
    })
    // =========================================================================
    // divmod
    // =========================================================================
    ..add('polynomialDivmod/basic_division', (ctx) {
      final (q, r) = polynomialDivmod([5, 1, 3, 2], [2, 1]);
      expectPoly(q, [3, -1, 2]);
      expectPoly(r, [-1]);
      return const Pass();
    })
    ..add('polynomialDivmod/verify_identity', (ctx) {
      final a = [5, 1, 3, 2];
      final b = [2, 1];
      final (q, r) = polynomialDivmod(a, b);
      final bq = polynomialAdd(polynomialMultiply(b, q), r);
      expectPoly(bq, a);
      return const Pass();
    })
    ..add('polynomialDivmod/degree_remainder_lt_divisor', (ctx) {
      final a = [5, 1, 3, 2];
      final b = [2, 1];
      final (_, r) = polynomialDivmod(a, b);
      expect(polynomialDegree(r)).toBeLessThan(polynomialDegree(b));
      return const Pass();
    })
    ..add('polynomialDivmod/lower_degree_dividend', (ctx) {
      final (q, r) = polynomialDivmod([1, 2], [1, 2, 3]);
      expectPoly(q, []);
      expectPoly(r, [1, 2]);
      return const Pass();
    })
    ..add('polynomialDivmod/exact_division', (ctx) {
      final (q, r) = polynomialDivmod([6, 11, 6, 1], [1, 1]);
      expectPoly(r, []);
      expectPoly(polynomialMultiply(q, [1, 1]), [6, 11, 6, 1]);
      return const Pass();
    })
    ..add('polynomialDivmod/divide_by_zero_throws_ArgumentError', (ctx) {
      _expectThrows<ArgumentError>(() => polynomialDivmod([1, 2], []));
      _expectThrows<ArgumentError>(() => polynomialDivmod([1, 2], [0]));
      return const Pass();
    })
    // =========================================================================
    // divide and mod
    // =========================================================================
    ..add('polynomialDivide_and_mod/divide_returns_quotient', (ctx) {
      expectPoly(polynomialDivide([5, 1, 3, 2], [2, 1]), [3, -1, 2]);
      return const Pass();
    })
    ..add('polynomialDivide_and_mod/mod_returns_remainder', (ctx) {
      expectPoly(polynomialMod([5, 1, 3, 2], [2, 1]), [-1]);
      return const Pass();
    })
    // =========================================================================
    // evaluate
    // =========================================================================
    ..add('polynomialEvaluate/at_4', (ctx) {
      _expectClose(polynomialEvaluate([3, 1, 2], 4), 39, 1e-10);
      return const Pass();
    })
    ..add('polynomialEvaluate/zero_polynomial', (ctx) {
      expect(polynomialEvaluate([], 5)).toEqual(0);
      expect(polynomialEvaluate([0], 100)).toEqual(0);
      return const Pass();
    })
    ..add('polynomialEvaluate/constant_polynomial', (ctx) {
      _expectClose(polynomialEvaluate([7], 100), 7, 1e-10);
      _expectClose(polynomialEvaluate([7], 0), 7, 1e-10);
      return const Pass();
    })
    ..add('polynomialEvaluate/at_zero_returns_constant_term', (ctx) {
      _expectClose(polynomialEvaluate([3, 1, 2], 0), 3, 1e-10);
      return const Pass();
    })
    ..add('polynomialEvaluate/at_one_returns_coefficient_sum', (ctx) {
      _expectClose(polynomialEvaluate([1, 2, 3], 1), 6, 1e-10);
      return const Pass();
    })
    ..add('polynomialEvaluate/horner_matches_naive', (ctx) {
      final p = [5, 0, -3, 1];
      _expectClose(polynomialEvaluate(p, 2), 1, 1e-10);
      return const Pass();
    })
    // =========================================================================
    // gcd
    // =========================================================================
    ..add('polynomialGcd/with_zero_right', (ctx) {
      expectPoly(polynomialGcd([1, 2, 1], []), [1, 2, 1]);
      return const Pass();
    })
    ..add('polynomialGcd/with_zero_left', (ctx) {
      expectPoly(polynomialGcd([], [1, 2, 1]), [1, 2, 1]);
      return const Pass();
    })
    ..add('polynomialGcd/self', (ctx) {
      final p = [2, 3, 1];
      expectPoly(polynomialGcd(p, p), p);
      return const Pass();
    })
    ..add('polynomialGcd/coprime_is_constant', (ctx) {
      final g = polynomialGcd([6, 7, 1], [6, 5, 1]);
      expect(polynomialDegree(polynomialMod([6, 7, 1], g))).toBeLessThan(0);
      expect(polynomialDegree(polynomialMod([6, 5, 1], g))).toBeLessThan(0);
      return const Pass();
    })
    ..add('polynomialGcd/divides_both_inputs', (ctx) {
      final a = [2, 3, 1];
      final b = [3, 4, 1];
      final g = polynomialGcd(a, b);
      expect(polynomialDegree(polynomialMod(a, g))).toBeLessThan(0);
      expect(polynomialDegree(polynomialMod(b, g))).toBeLessThan(0);
      return const Pass();
    })
    // =========================================================================
    // edge cases & constants
    // =========================================================================
    ..add('edge_cases/all_operations_with_zero_polynomial', (ctx) {
      expectPoly(polynomialAdd([], []), []);
      expectPoly(polynomialSubtract([], []), []);
      expectPoly(polynomialMultiply([], []), []);
      expect(polynomialEvaluate([], 42)).toEqual(0);
      return const Pass();
    })
    ..add('edge_cases/add_two_big_polynomials', (ctx) {
      final a = List<num>.generate(100, (i) => i.toDouble());
      final b = List<num>.generate(100, (i) => (100 - i).toDouble());
      final sum = polynomialAdd(a, b);
      for (int i = 0; i < 100; i++) {
        _expectClose(sum[i], 100, 1e-10);
      }
      return const Pass();
    })
    ..add('constants/version_is_defined', (ctx) {
      expect(version.isNotEmpty).toBeTruthy();
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
