/// VIS03 geometric estimation from point correspondences.
///
/// The Dart lane of the Rust `vis-geometric-estimation` crate.
/// Given a handful of point correspondences — where a landmark
/// actually sits, and where it should sit — solve for the
/// geometric transform between them: the 3x3 matrices that
/// perspective warps *apply*, produced from real point
/// measurements. Both families solve *exactly* from the minimum
/// point count, never as a least-squares fit.
library;

import 'package:coding_adventures_matrix/matrix.dart';

/// Why [estimateAffine]/[estimateHomography] could not produce a
/// transform.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, EstimationError>`.
sealed class EstimationError implements Exception {
  const EstimationError();
}

/// `estimateAffine` needs exactly 3 correspondences,
/// `estimateHomography` needs exactly 4. [got] is the larger of
/// the two lengths when they disagree, so it's always a concrete,
/// informative number.
final class WrongPointCount extends EstimationError {
  const WrongPointCount({required this.needed, required this.got});

  /// The exact count this function requires.
  final int needed;

  /// What was actually supplied.
  final int got;

  @override
  bool operator ==(Object other) =>
      other is WrongPointCount && other.needed == needed && other.got == got;

  @override
  int get hashCode => Object.hash(needed, got);

  /// Diagnostic rendering (the reference pins no error text).
  @override
  String toString() => 'WrongPointCount(needed: $needed, got: $got)';
}

/// The underlying linear system was singular — degenerate input
/// (collinear or coincident points) with no unique solution.
/// Carries `solve`'s own message unchanged, not re-derived.
final class Degenerate extends EstimationError {
  const Degenerate(this.message);

  final String message;

  @override
  bool operator ==(Object other) =>
      other is Degenerate && other.message == message;

  @override
  int get hashCode => message.hashCode;

  /// Diagnostic rendering (the reference pins no error text).
  @override
  String toString() => 'Degenerate: $message';
}

void _checkPointCount(
    List<(double, double)> from, List<(double, double)> to, int needed) {
  if (from.length != needed || to.length != needed) {
    throw WrongPointCount(
        needed: needed, got: from.length > to.length ? from.length : to.length);
  }
}

/// Estimate the 3x3 homogeneous affine transform mapping
/// `from[i]` to `to[i]`, for exactly 3 correspondences.
List<List<double>> estimateAffine(
    List<(double, double)> from, List<(double, double)> to) {
  _checkPointCount(from, to, 3);

  // x' = a*x + b*y + c, y' = d*x + e*y + f -- the same 3x3 matrix M
  // determines both (a,b,c) and (d,e,f), against two different
  // right-hand sides.
  final m = Matrix([
    [from[0].$1, from[0].$2, 1.0],
    [from[1].$1, from[1].$2, 1.0],
    [from[2].$1, from[2].$2, 1.0],
  ]);
  // The matrix is square 3x3 and both right-hand sides have 3
  // entries by construction, so only the singular failure can
  // surface from solve(); anything else would be a bug above.
  List<double> abc;
  List<double> def;
  try {
    abc = m.solve([to[0].$1, to[1].$1, to[2].$1]);
    def = m.solve([to[0].$2, to[1].$2, to[2].$2]);
  } on StateError catch (e) {
    throw Degenerate(e.message);
  }

  return [
    [abc[0], abc[1], abc[2]],
    [def[0], def[1], def[2]],
    [0.0, 0.0, 1.0],
  ];
}

/// Estimate the 3x3 homography mapping `from[i]` to `to[i]`, for
/// exactly 4 correspondences, via the standard DLT construction
/// normalized so `h33 = 1`.
List<List<double>> estimateHomography(
    List<(double, double)> from, List<(double, double)> to) {
  _checkPointCount(from, to, 4);

  // Unknowns: [h11, h12, h13, h21, h22, h23, h31, h32], with h33
  // fixed to 1. Two rows per correspondence.
  final rows = <List<double>>[];
  final b = <double>[];
  for (var i = 0; i < 4; i++) {
    final (x, y) = from[i];
    final (xp, yp) = to[i];
    rows.add([x, y, 1.0, 0.0, 0.0, 0.0, -x * xp, -y * xp]);
    b.add(xp);
    rows.add([0.0, 0.0, 0.0, x, y, 1.0, -x * yp, -y * yp]);
    b.add(yp);
  }
  final a = Matrix(rows);
  // Square 8x8 with an 8-entry right-hand side by construction:
  // only the singular failure can surface.
  final List<double> h;
  try {
    h = a.solve(b);
  } on StateError catch (e) {
    throw Degenerate(e.message);
  }

  return [
    [h[0], h[1], h[2]],
    [h[3], h[4], h[5]],
    [h[6], h[7], 1.0],
  ];
}
