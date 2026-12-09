/// Mirror tests for `coding_adventures_vis_geometric_estimation`:
/// the reference unit tests in
/// `vis-geometric-estimation/src/lib.rs`, ported 1:1.
library;

import 'dart:math' as math;

import 'package:coding_adventures_vis_geometric_estimation/vis_geometric_estimation.dart';
import 'package:test/test.dart';

void assertClose(double a, double b, double tol) {
  expect((a - b).abs() <= tol, isTrue,
      reason: '$a not close to $b (tolerance $tol)');
}

/// Apply a 3x3 homogeneous matrix to a point, dividing through by
/// the homogeneous (third) component.
(double, double) apply(List<List<double>> m, (double, double) p) {
  final (x, y) = p;
  final u = m[0][0] * x + m[0][1] * y + m[0][2];
  final v = m[1][0] * x + m[1][1] * y + m[1][2];
  final w = m[2][0] * x + m[2][1] * y + m[2][2];
  return (u / w, v / w);
}

void main() {
  test('affine_identity', () {
    const pts = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
    final m = estimateAffine(pts, pts);
    final heldOut = apply(m, (3.7, -2.1));
    assertClose(heldOut.$1, 3.7, 1e-9);
    assertClose(heldOut.$2, -2.1, 1e-9);
  });

  test('affine_pure_translation', () {
    const from = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
    const to = [(10.0, 5.0), (11.0, 5.0), (10.0, 6.0)];
    final m = estimateAffine(from, to);
    final heldOut = apply(m, (2.0, 3.0));
    assertClose(heldOut.$1, 12.0, 1e-9);
    assertClose(heldOut.$2, 8.0, 1e-9);
  });

  test('affine_rotation_scale_translation_round_trip', () {
    // Known transform: rotate 30 degrees, scale 2x, translate (5, -3).
    final theta = math.pi / 6.0;
    final cosT = math.cos(theta);
    final sinT = math.sin(theta);
    final known = [
      [2.0 * cosT, -2.0 * sinT, 5.0],
      [2.0 * sinT, 2.0 * cosT, -3.0],
      [0.0, 0.0, 1.0],
    ];
    const from = [(1.0, 0.0), (0.0, 1.0), (2.0, 3.0)];
    final to = [for (final p in from) apply(known, p)];

    final recovered = estimateAffine(from, to);
    // A held-out point not used to estimate the transform.
    const heldOutSrc = (-4.0, 7.5);
    final expected = apply(known, heldOutSrc);
    final actual = apply(recovered, heldOutSrc);
    assertClose(actual.$1, expected.$1, 1e-6);
    assertClose(actual.$2, expected.$2, 1e-6);
  });

  test('affine_rejects_collinear_points', () {
    const from = [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0)]; // all on y=0
    const to = [(0.0, 0.0), (1.0, 1.0), (2.0, 2.0)];
    try {
      estimateAffine(from, to);
      fail('expected Degenerate');
    } on Degenerate {
      // Expected.
    }
  });

  test('affine_rejects_wrong_point_count', () {
    const two = [(0.0, 0.0), (1.0, 0.0)];
    const three = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
    const four = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)];
    expect(() => estimateAffine(two, two),
        throwsA(const WrongPointCount(needed: 3, got: 2)));
    expect(() => estimateAffine(four, four),
        throwsA(const WrongPointCount(needed: 3, got: 4)));
    // Length mismatch between from and to.
    expect(() => estimateAffine(three, two),
        throwsA(const WrongPointCount(needed: 3, got: 3)));
  });

  test('homography_identity', () {
    const pts = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)];
    final m = estimateHomography(pts, pts);
    final heldOut = apply(m, (0.25, 0.75));
    assertClose(heldOut.$1, 0.25, 1e-6);
    assertClose(heldOut.$2, 0.75, 1e-6);
  });

  test('homography_with_real_perspective_term_round_trips', () {
    // A known homography with a genuine perspective component
    // (h31, h32 both nonzero) -- not reducible to an affine map.
    const known = [
      [1.2, 0.1, 0.5],
      [-0.2, 0.9, 0.3],
      [0.0007, -0.0003, 1.0]
    ];
    const from = [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0), (10.0, 10.0)];
    final to = [for (final p in from) apply(known, p)];

    final recovered = estimateHomography(from, to);
    const heldOutSrc = (4.0, 6.0);
    final expected = apply(known, heldOutSrc);
    final actual = apply(recovered, heldOutSrc);
    assertClose(actual.$1, expected.$1, 1e-6);
    assertClose(actual.$2, expected.$2, 1e-6);
  });

  test('homography_rejects_collinear_points', () {
    const from = [(0.0, 0.0), (1.0, 0.0), (2.0, 0.0), (3.0, 0.0)]; // all on y=0
    const to = [(0.0, 0.0), (1.0, 1.0), (2.0, 2.0), (3.0, 3.0)];
    try {
      estimateHomography(from, to);
      fail('expected Degenerate');
    } on Degenerate {
      // Expected.
    }
  });

  test('homography_rejects_coincident_points', () {
    const from = [(0.0, 0.0), (0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]; // duplicate
    const to = [(0.0, 0.0), (0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
    try {
      estimateHomography(from, to);
      fail('expected Degenerate');
    } on Degenerate {
      // Expected.
    }
  });

  test('homography_rejects_wrong_point_count', () {
    const three = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
    const five = [
      (0.0, 0.0),
      (1.0, 0.0),
      (0.0, 1.0),
      (1.0, 1.0),
      (2.0, 2.0),
    ];
    expect(() => estimateHomography(three, three),
        throwsA(const WrongPointCount(needed: 4, got: 3)));
    expect(() => estimateHomography(five, five),
        throwsA(const WrongPointCount(needed: 4, got: 5)));
  });

  test('affine_is_a_special_case_of_homography', () {
    // A known affine transform (h31 = h32 = 0 implicitly).
    const knownAffine = [
      [1.5, 0.3, 2.0],
      [-0.4, 1.1, -1.0],
      [0.0, 0.0, 1.0]
    ];
    const three = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
    const four = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)];

    final toThree = [for (final p in three) apply(knownAffine, p)];
    final toFour = [for (final p in four) apply(knownAffine, p)];

    final viaAffine = estimateAffine(three, toThree);
    final viaHomography = estimateHomography(four, toFour);

    const heldOutSrc = (5.0, -2.0);
    final a = apply(viaAffine, heldOutSrc);
    final b = apply(viaHomography, heldOutSrc);
    assertClose(a.$1, b.$1, 1e-6);
    assertClose(a.$2, b.$2, 1e-6);
  });

  test('does_not_panic_on_empty_slices', () {
    const empty = <(double, double)>[];
    expect(() => estimateAffine(empty, empty), throwsA(isA<EstimationError>()));
    expect(() => estimateHomography(empty, empty),
        throwsA(isA<EstimationError>()));
  });
}
