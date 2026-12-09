/// Property tests for `coding_adventures_vis_geometric_estimation`,
/// using the in-lane `pbt` package: translation recovery,
/// fitting-point interpolation, error determinism, and count
/// rules — all with fixed seeds.
library;

import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:coding_adventures_vis_geometric_estimation/vis_geometric_estimation.dart';
import 'package:test/test.dart';

import 'mirror_test.dart' show apply;

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

void main() {
  group('properties', () {
    test('translations_recover_exactly', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.from(-500), BigInt.from(500)),
        Gen.integer(BigInt.from(-500), BigInt.from(500)),
      );
      _check(
        'translation',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(8701),
          PbtOptions(numTests: 200, seed: BigInt.from(8701)),
          (rng) => gen.sample(rng),
          (t) {
            final dx = t.$1.toDouble() / 10.0;
            final dy = t.$2.toDouble() / 10.0;
            const from = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)];
            final to = [
              (dx, dy),
              (1.0 + dx, dy),
              (dx, 1.0 + dy),
            ];
            final m = estimateAffine(from, to);
            if ((m[0][2] - dx).abs() > 1e-9 || (m[1][2] - dy).abs() > 1e-9) {
              return false;
            }
            final mapped = apply(m, (7.5, -3.25));
            return (mapped.$1 - (7.5 + dx)).abs() < 1e-9 &&
                (mapped.$2 - (-3.25 + dy)).abs() < 1e-9;
          },
        ),
      );
    });

    test('affine_interpolates_fitting_triangle', () {
      final gen =
          Gen.list(6, 6, Gen.integer(BigInt.from(-200), BigInt.from(200)));
      _check(
        'interpolation',
        checkProperty<List<BigInt>>(
          BigInt.from(8702),
          PbtOptions(numTests: 200, seed: BigInt.from(8702)),
          (rng) => gen.sample(rng),
          (coords) {
            final v = [for (final c in coords) c.toDouble() / 10.0];
            final from = [(v[0], v[1]), (v[2], v[3]), (v[4], v[5])];
            // Translate the triangle by (3, -2).
            final to = [for (final p in from) (p.$1 + 3.0, p.$2 - 2.0)];
            try {
              final m = estimateAffine(from, to);
              for (var i = 0; i < 3; i++) {
                final mapped = apply(m, from[i]);
                if ((mapped.$1 - to[i].$1).abs() > 1e-6 ||
                    (mapped.$2 - to[i].$2).abs() > 1e-6) {
                  return false;
                }
              }
              return true;
            } on Degenerate {
              // Degenerate input triangles (collinear/duplicate)
              // fail rather than misbehave.
              return true;
            }
          },
        ),
      );
    });

    test('count_errors_are_deterministic', () {
      final gen = Gen.tuple2(
        Gen.integer(BigInt.zero, BigInt.from(7)),
        Gen.integer(BigInt.zero, BigInt.from(7)),
      );
      _check(
        'count-determinism',
        checkProperty<(BigInt, BigInt)>(
          BigInt.from(8703),
          PbtOptions(numTests: 200, seed: BigInt.from(8703)),
          (rng) => gen.sample(rng),
          (t) {
            final nf = t.$1.toInt();
            final nt = t.$2.toInt();
            final from = [for (var i = 0; i < nf; i++) (i.toDouble(), 0.0)];
            final to = [for (var i = 0; i < nt; i++) (i.toDouble(), 0.0)];
            Object? runAffine() {
              try {
                estimateAffine(from, to);
              } on EstimationError catch (e) {
                return e;
              }
              return null;
            }

            final a = runAffine();
            final b = runAffine();
            if (a != b) {
              return false;
            }
            if (nf == 3 && nt == 3) {
              // Collinear fixtures: Degenerate or (impossibly)
              // success — either way, deterministic.
              return true;
            }
            return a == WrongPointCount(needed: 3, got: nf > nt ? nf : nt);
          },
        ),
      );
    });

    test('homography_identity_recovers', () {
      final gen =
          Gen.list(8, 8, Gen.integer(BigInt.from(-100), BigInt.from(100)));
      _check(
        'homography-identity',
        checkProperty<List<BigInt>>(
          BigInt.from(8704),
          PbtOptions(numTests: 100, seed: BigInt.from(8704)),
          (rng) => gen.sample(rng),
          (coords) {
            final v = [for (final c in coords) c.toDouble() / 10.0];
            final pts = [
              (v[0], v[1]),
              (v[2], v[3]),
              (v[4], v[5]),
              (v[6], v[7])
            ];
            try {
              final m = estimateHomography(pts, pts);
              final mapped = apply(m, (1.5, -2.5));
              return (mapped.$1 - 1.5).abs() < 1e-4 &&
                  (mapped.$2 + 2.5).abs() < 1e-4;
            } on Degenerate {
              return true;
            }
          },
        ),
      );
    });
  });
}
