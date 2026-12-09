/// Edge tests: value semantics, exact degenerate passthrough,
/// count-rule corners, matrix shapes, and the crate-docs example.
library;

import 'package:coding_adventures_vis_geometric_estimation/vis_geometric_estimation.dart';
import 'package:test/test.dart';

import 'mirror_test.dart' show apply, assertClose;

void main() {
  test('error_value_semantics', () {
    expect(const WrongPointCount(needed: 3, got: 2),
        const WrongPointCount(needed: 3, got: 2));
    expect(const WrongPointCount(needed: 3, got: 2).hashCode,
        const WrongPointCount(needed: 3, got: 2).hashCode);
    expect(const WrongPointCount(needed: 3, got: 2),
        isNot(const WrongPointCount(needed: 3, got: 3)));
    expect(const WrongPointCount(needed: 3, got: 2),
        isNot(const WrongPointCount(needed: 4, got: 2)));
    expect(const Degenerate('m'), const Degenerate('m'));
    expect(const Degenerate('m').hashCode, const Degenerate('m').hashCode);
    expect(const Degenerate('m'), isNot(const Degenerate('n')));
    expect(
        const WrongPointCount(needed: 3, got: 2), isNot(const Degenerate('m')));
    expect(const WrongPointCount(needed: 3, got: 2), isNot('an error'));
  });

  test('error_message_text', () {
    expect(const WrongPointCount(needed: 3, got: 2).toString(),
        'WrongPointCount(needed: 3, got: 2)');
    expect(const Degenerate('boom').toString(), 'Degenerate: boom');
  });

  test('degenerate_carries_solve_message_unchanged', () {
    // The message is solve()'s own text, not re-derived.
    const from = [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0)];
    const to = [(0.0, 0.0), (1.0, 1.0), (2.0, 2.0)];
    try {
      estimateAffine(from, to);
      fail('expected Degenerate');
    } on Degenerate catch (e) {
      expect(e.message,
          'matrix is singular (or numerically indistinguishable from singular)');
    }
  });

  test('got_is_max_of_mismatched_lengths', () {
    const three = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
    const five = [
      (0.0, 0.0),
      (1.0, 0.0),
      (0.0, 1.0),
      (1.0, 1.0),
      (2.0, 2.0),
    ];
    // to longer than from.
    expect(() => estimateAffine(three, five),
        throwsA(const WrongPointCount(needed: 3, got: 5)));
    // from longer than to.
    expect(() => estimateHomography(five, three),
        throwsA(const WrongPointCount(needed: 4, got: 5)));
  });

  test('affine_third_row_is_identity', () {
    const from = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
    const to = [(10.0, 5.0), (11.0, 5.0), (10.0, 6.0)];
    final m = estimateAffine(from, to);
    expect(m[2], [0.0, 0.0, 1.0]);
  });

  test('homography_h33_is_one', () {
    const pts = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)];
    final m = estimateHomography(pts, pts);
    expect(m[2][2], 1.0);
  });

  test('affine_maps_fitting_points_nearly_exactly', () {
    const from = [(1.0, 2.0), (4.0, 1.0), (2.0, 5.0)];
    const to = [(3.0, 1.0), (0.0, 4.0), (5.0, 2.0)];
    final m = estimateAffine(from, to);
    for (var i = 0; i < 3; i++) {
      final mapped = apply(m, from[i]);
      assertClose(mapped.$1, to[i].$1, 1e-9);
      assertClose(mapped.$2, to[i].$2, 1e-9);
    }
  });

  test('doc_comment_example', () {
    // The translation example from the crate docs.
    const from = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
    const to = [(10.0, 5.0), (11.0, 5.0), (10.0, 6.0)];
    final m = estimateAffine(from, to);
    assertClose(m[0][2], 10.0, 1e-9); // c
    assertClose(m[1][2], 5.0, 1e-9); // f
  });

  test('reflection_is_affine', () {
    // Mirror across y = x: exact, well-conditioned.
    const from = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
    const to = [(0.0, 0.0), (0.0, 1.0), (1.0, 0.0)];
    final m = estimateAffine(from, to);
    final mapped = apply(m, (2.0, 3.0));
    assertClose(mapped.$1, 3.0, 1e-9);
    assertClose(mapped.$2, 2.0, 1e-9);
  });

  test('near_collinear_affine_still_solves', () {
    // Not exactly singular: a thin but valid triangle.
    const from = [(0.0, 0.0), (1.0, 0.0), (0.5, 1e-4)];
    const to = [(0.0, 0.0), (1.0, 0.0), (0.5, 1e-4)];
    final m = estimateAffine(from, to);
    final mapped = apply(m, (0.25, 5e-5));
    assertClose(mapped.$1, 0.25, 1e-6);
    assertClose(mapped.$2, 5e-5, 1e-9);
  });
}
