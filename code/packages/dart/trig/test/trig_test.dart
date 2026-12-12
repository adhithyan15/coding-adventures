import 'dart:io';
import 'dart:math' as math;

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:coding_adventures_trig/trig.dart' as trig;

const tolerance = 1e-10;

void _expectCloseTo(double actual, double expected, [double tol = tolerance]) {
  expect((actual - expected).abs() <= tol).toBeTruthy();
}

void _expectThrowsArgumentError(void Function() body) {
  try {
    body();
  } on ArgumentError {
    return;
  }
  throw BootstrapAssertionError('expected ArgumentError to be thrown');
}

Future<void> main(List<String> args) async {
  final suite = Suite()
    ..add('angle_constants/shared-full-and-quarter-rotation', (_) {
      expect(trig.pi).toBe(3.141592653589793);
      expect(trig.twoPi).toBe(trig.pi * 2.0);
      expect(trig.halfPi).toBe(trig.pi / 2.0);
      return const Pass();
    })
    ..add('sin_cos/match-PHY00-special-angles', (_) {
      final sineCases = <(double, double)>[
        (0.0, 0.0),
        (trig.pi / 6.0, 0.5),
        (trig.pi / 4.0, 0.7071067811865476),
        (trig.pi / 3.0, 0.8660254037844386),
        (trig.halfPi, 1.0),
        (trig.pi, 0.0),
        (3.0 * trig.halfPi, -1.0),
        (trig.twoPi, 0.0),
      ];
      final cosineCases = <(double, double)>[
        (0.0, 1.0),
        (trig.pi / 6.0, 0.8660254037844386),
        (trig.pi / 4.0, 0.7071067811865476),
        (trig.pi / 3.0, 0.5),
        (trig.halfPi, 0.0),
        (trig.pi, -1.0),
        (3.0 * trig.halfPi, 0.0),
        (trig.twoPi, 1.0),
      ];

      for (final (angle, expected) in sineCases) {
        _expectCloseTo(trig.sin(angle), expected);
      }
      for (final (angle, expected) in cosineCases) {
        _expectCloseTo(trig.cos(angle), expected);
      }
      return const Pass();
    })
    ..add('sin_cos/preserve-symmetry-and-pythagorean-identity', (_) {
      for (final angle in [0.0, 0.5, 1.0, 1.5, 2.7, -2.5, 5.5]) {
        _expectCloseTo(trig.sin(-angle), -trig.sin(angle));
        _expectCloseTo(trig.cos(-angle), trig.cos(angle));
        final sine = trig.sin(angle);
        final cosine = trig.cos(angle);
        _expectCloseTo(sine * sine + cosine * cosine, 1.0);
      }
      return const Pass();
    })
    ..add('sin_cos/range-reduce-large-positive-and-negative-inputs', (_) {
      _expectCloseTo(trig.sin(1000.0 * trig.pi), 0.0);
      _expectCloseTo(trig.cos(1000.0 * trig.pi), 1.0);
      _expectCloseTo(trig.sin(-100.0), -trig.sin(100.0));
      return const Pass();
    })
    ..add('sin_cos/meet-PHY00-finite-range-precision-target', (_) {
      for (final angle in [
        -1e6,
        -12345.6789,
        -100.0,
        -3.25,
        -0.001,
        0.001,
        3.25,
        100.0,
        12345.6789,
        1e6,
      ]) {
        _expectCloseTo(trig.sin(angle), math.sin(angle));
        _expectCloseTo(trig.cos(angle), math.cos(angle));
        _expectCloseTo(trig.atan(angle), math.atan(angle));
      }
      return const Pass();
    })
    ..add('angle_conversion/converts-and-round-trips-degrees-radians', (_) {
      _expectCloseTo(trig.radians(180.0), trig.pi);
      _expectCloseTo(trig.radians(90.0), trig.halfPi);
      _expectCloseTo(trig.degrees(trig.pi), 180.0);
      _expectCloseTo(trig.degrees(trig.halfPi), 90.0);

      for (final degrees in [0.0, 30.0, 45.0, 90.0, 180.0, 360.0]) {
        _expectCloseTo(trig.degrees(trig.radians(degrees)), degrees);
      }
      return const Pass();
    })
    ..add('sqrt/uses-PHY00-newton-convergence-contract', (_) {
      for (final (value, expected) in <(double, double)>[
        (0.0, 0.0),
        (1.0, 1.0),
        (4.0, 2.0),
        (9.0, 3.0),
        (2.0, 1.41421356237),
        (0.25, 0.5),
        (1e10, 1e5),
      ]) {
        _expectCloseTo(trig.sqrt(value), expected);
      }
      return const Pass();
    })
    ..add('sqrt/rejects-negative-input', (_) {
      _expectThrowsArgumentError(() => trig.sqrt(-1.0));
      return const Pass();
    })
    ..add('sqrt/covers-tiny-subnormal-infinite-signed-zero', (_) {
      final tiny = trig.sqrt(1e-100);
      expect((tiny - 1e-50).abs() / 1e-50).toBeLessThan(1e-12);

      final subnormalExpected = math.sqrt(double.minPositive);
      final subnormalActual = trig.sqrt(double.minPositive);
      expect(
        (subnormalActual - subnormalExpected).abs() / subnormalExpected,
      ).toBeLessThan(1e-12);

      expect(trig.sqrt(double.infinity)).toBe(double.infinity);
      expect(trig.sqrt(double.nan).isNaN).toBeTruthy();
      expect(trig.sqrt(-0.0).isNegative).toBeTruthy();
      return const Pass();
    })
    ..add('tan_atan_atan2/computes-tangent-and-pole-sentinels', (_) {
      _expectCloseTo(trig.tan(0.0), 0.0);
      _expectCloseTo(trig.tan(trig.pi / 4.0), 1.0);
      _expectCloseTo(trig.tan(-trig.pi / 4.0), -1.0);
      expect(trig.tan(trig.halfPi)).toBe(1e308);
      expect(trig.tan(-trig.halfPi)).toBe(-1e308);
      return const Pass();
    })
    ..add('tan_atan_atan2/covers-arctangent-reductions-and-inversion', (_) {
      final rootThree = trig.sqrt(3.0);
      _expectCloseTo(trig.atan(0.0), 0.0);
      _expectCloseTo(trig.atan(1.0), trig.pi / 4.0);
      _expectCloseTo(trig.atan(-1.0), -trig.pi / 4.0);
      _expectCloseTo(trig.atan(rootThree), trig.pi / 3.0);
      _expectCloseTo(trig.atan(1.0 / rootThree), trig.pi / 6.0);
      _expectCloseTo(trig.atan(trig.tan(trig.pi / 4.0)), trig.pi / 4.0);
      _expectCloseTo(trig.atan(1e10), trig.halfPi, 1e-5);
      _expectCloseTo(trig.atan(-1e10), -trig.halfPi, 1e-5);
      return const Pass();
    })
    ..add('tan_atan_atan2/preserves-tiny-inputs-and-negative-zero', (_) {
      expect(trig.atan(-0.0).isNegative).toBeTruthy();
      expect(trig.atan(1.0 / 1073741824.0)).toBe(1.0 / 1073741824.0);
      expect(trig.atan(double.minPositive)).toBe(double.minPositive);
      expect(trig.atan(-double.minPositive)).toBe(-double.minPositive);
      return const Pass();
    })
    ..add('tan_atan_atan2/selects-axes-origin-and-every-quadrant', (_) {
      for (final (y, x, expected) in <(double, double, double)>[
        (0.0, 1.0, 0.0),
        (1.0, 0.0, trig.halfPi),
        (0.0, -1.0, trig.pi),
        (-1.0, 0.0, -trig.halfPi),
        (0.0, 0.0, 0.0),
        (1.0, 1.0, trig.pi / 4.0),
        (1.0, -1.0, 3.0 * trig.pi / 4.0),
        (-1.0, -1.0, -3.0 * trig.pi / 4.0),
        (-1.0, 1.0, -trig.pi / 4.0),
      ]) {
        _expectCloseTo(trig.atan2(y, x), expected);
      }
      return const Pass();
    });

  exitCode = await runMain(suite, args);
}
