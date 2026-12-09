/// Property tests for `coding_adventures_fixed_point`,
/// using the in-lane `pbt` package: full-domain arithmetic
/// against the exact oracle, every mode, and flag/model
/// agreement — all with fixed seeds.
library;

import 'package:coding_adventures_fixed_point/fixed_point.dart';
import 'package:coding_adventures_pbt/coding_adventures_pbt.dart';
import 'package:test/test.dart';

void _check(String name, Verdict verdict) {
  if (verdict is Fail) {
    fail('$name falsified: [${verdict.failureId}] ${verdict.message}');
  }
}

BigInt _b(int v) => BigInt.from(v);

final BigInt _scale = BigInt.from(65536);
final BigInt _i32Min = BigInt.from(-2147483648);
final BigInt _i32Max = BigInt.from(2147483647);

BigInt _oracleRounded(BigInt n, BigInt d, RoundingMode mode) {
  final towardZero = n ~/ d;
  final remainder = n.remainder(d);
  final floor = remainder.isNegative ? towardZero - BigInt.one : towardZero;
  final ceil = remainder > BigInt.zero ? towardZero + BigInt.one : towardZero;
  switch (mode) {
    case RoundingMode.towardZero:
      return n.isNegative ? ceil : floor;
    case RoundingMode.floor:
      return floor;
    case RoundingMode.ceil:
      return ceil;
    case RoundingMode.nearestEven:
      final fromFloor = n - floor * d;
      final toCeil = ceil * d - n;
      final order = fromFloor.compareTo(toCeil);
      if (order < 0) {
        return floor;
      }
      if (order > 0) {
        return ceil;
      }
      return floor.isEven ? floor : ceil;
  }
}

(int? ok, Q16Error? error) _oracleChecked(BigInt raw) {
  if (raw < _i32Min || raw > _i32Max) {
    return (null, Q16Error.overflow);
  }
  return (raw.toInt(), null);
}

bool _checkChecked(
  int? actualOk,
  Q16Error? actualError,
  (int? ok, Q16Error? error) oracle,
) =>
    actualOk == oracle.$1 && actualError == oracle.$2;

bool _checkSaturated(
  SaturatingResult actual,
  BigInt exact,
) {
  final overflowed = exact < _i32Min || exact > _i32Max;
  final bounded = overflowed
      ? (exact < _i32Min ? _i32Min.toInt() : _i32Max.toInt())
      : exact.toInt();
  return actual.value.raw == bounded && actual.overflowed == overflowed;
}

Gen<int> _anyI32() => Gen(
      (rng) => Gen.integer(_b(-2147483648), _b(2147483647)).sample(rng).toInt(),
    );

Gen<RoundingMode> _anyMode() => Gen(
      (rng) =>
          RoundingMode.values[Gen.integer(_b(0), _b(3)).sample(rng).toInt()],
    );

void main() {
  group('properties', () {
    test('add and sub match the oracle over the full domain', () {
      final gen = Gen.tuple2(_anyI32(), _anyI32());
      for (final op in ['add', 'sub']) {
        _check(
          '$op oracle',
          checkProperty<(int, int)>(
            _b(op == 'add' ? 14201 : 14202),
            PbtOptions(
              numTests: 500,
              seed: _b(op == 'add' ? 14201 : 14202),
            ),
            (rng) => gen.sample(rng),
            (t) {
              final exact = op == 'add'
                  ? BigInt.from(t.$1) + BigInt.from(t.$2)
                  : BigInt.from(t.$1) - BigInt.from(t.$2);
              int? actualOk;
              Q16Error? actualError;
              try {
                actualOk = (op == 'add'
                        ? checkedAdd(Q16.fromRaw(t.$1), Q16.fromRaw(t.$2))
                        : checkedSub(Q16.fromRaw(t.$1), Q16.fromRaw(t.$2)))
                    .raw;
              } on Q16Error catch (e) {
                actualError = e;
              }
              if (!_checkChecked(
                actualOk,
                actualError,
                _oracleChecked(exact),
              )) {
                return false;
              }
              final saturated = op == 'add'
                  ? saturatingAdd(Q16.fromRaw(t.$1), Q16.fromRaw(t.$2))
                  : saturatingSub(Q16.fromRaw(t.$1), Q16.fromRaw(t.$2));
              return _checkSaturated(saturated, exact);
            },
          ),
        );
      }
    });

    test('mul div and conversions match the oracle in every mode', () {
      final gen = Gen.tuple3(_anyI32(), _anyI32(), _anyMode());
      _check(
        'mul oracle',
        checkProperty<(int, int, RoundingMode)>(
          _b(14203),
          PbtOptions(numTests: 500, seed: _b(14203)),
          (rng) => gen.sample(rng),
          (t) {
            final exact = _oracleRounded(
              BigInt.from(t.$1) * BigInt.from(t.$2),
              _scale,
              t.$3,
            );
            int? actualOk;
            Q16Error? actualError;
            try {
              actualOk = checkedMul(
                Q16.fromRaw(t.$1),
                Q16.fromRaw(t.$2),
                t.$3,
              ).raw;
            } on Q16Error catch (e) {
              actualError = e;
            }
            if (!_checkChecked(
              actualOk,
              actualError,
              _oracleChecked(exact),
            )) {
              return false;
            }
            return _checkSaturated(
              saturatingMul(
                Q16.fromRaw(t.$1),
                Q16.fromRaw(t.$2),
                t.$3,
              ),
              exact,
            );
          },
        ),
      );
      _check(
        'div oracle',
        checkProperty<(int, int, RoundingMode)>(
          _b(14204),
          PbtOptions(numTests: 500, seed: _b(14204)),
          (rng) => gen.sample(rng),
          (t) {
            if (t.$2 == 0) {
              try {
                checkedDiv(
                  Q16.fromRaw(t.$1),
                  Q16.fromRaw(t.$2),
                  t.$3,
                );
                return false;
              } on Q16Error catch (e) {
                if (e != Q16Error.divisionByZero) {
                  return false;
                }
              }
              try {
                saturatingDiv(
                  Q16.fromRaw(t.$1),
                  Q16.fromRaw(t.$2),
                  t.$3,
                );
                return false;
              } on Q16Error catch (e) {
                return e == Q16Error.divisionByZero;
              }
            }
            final b = BigInt.from(t.$2);
            final sign = b.isNegative ? -BigInt.one : BigInt.one;
            final exact = _oracleRounded(
              BigInt.from(t.$1) * _scale * sign,
              b.abs(),
              t.$3,
            );
            int? actualOk;
            Q16Error? actualError;
            try {
              actualOk = checkedDiv(
                Q16.fromRaw(t.$1),
                Q16.fromRaw(t.$2),
                t.$3,
              ).raw;
            } on Q16Error catch (e) {
              actualError = e;
            }
            if (!_checkChecked(
              actualOk,
              actualError,
              _oracleChecked(exact),
            )) {
              return false;
            }
            return _checkSaturated(
              saturatingDiv(
                Q16.fromRaw(t.$1),
                Q16.fromRaw(t.$2),
                t.$3,
              ),
              exact,
            );
          },
        ),
      );
      _check(
        'conversion oracle',
        checkProperty<(int, int, RoundingMode)>(
          _b(14205),
          PbtOptions(numTests: 500, seed: _b(14205)),
          (rng) => gen.sample(rng),
          (t) {
            // from_integer over the full i32 input domain.
            final fromExact = BigInt.from(t.$1) * _scale;
            int? fromOk;
            Q16Error? fromError;
            try {
              fromOk = fromInteger(t.$1).raw;
            } on Q16Error catch (e) {
              fromError = e;
            }
            if (!_checkChecked(
              fromOk,
              fromError,
              _oracleChecked(fromExact),
            )) {
              return false;
            }
            // to_integer over the full raw domain.
            final toOracle = _oracleRounded(
              BigInt.from(t.$2),
              _scale,
              t.$3,
            ).toInt();
            return toInteger(Q16.fromRaw(t.$2), t.$3) == toOracle;
          },
        ),
      );
    });

    test('saturating flags model exact escape', () {
      final gen = Gen.tuple3(_anyI32(), _anyI32(), _anyMode());
      _check(
        'flag model',
        checkProperty<(int, int, RoundingMode)>(
          _b(14206),
          PbtOptions(numTests: 300, seed: _b(14206)),
          (rng) => gen.sample(rng),
          (t) {
            final a = Q16.fromRaw(t.$1);
            final b = Q16.fromRaw(t.$2);
            final results = [
              saturatingAdd(a, b),
              saturatingSub(a, b),
              saturatingMul(a, b, t.$3),
            ];
            // Flags agree with clamping: an unflagged value is
            // its own exact result through the checked twin.
            final exacts = [
              BigInt.from(t.$1) + BigInt.from(t.$2),
              BigInt.from(t.$1) - BigInt.from(t.$2),
              _oracleRounded(
                BigInt.from(t.$1) * BigInt.from(t.$2),
                _scale,
                t.$3,
              ),
            ];
            for (var i = 0; i < 3; i++) {
              final inRange = exacts[i] >= _i32Min && exacts[i] <= _i32Max;
              if (results[i].overflowed == inRange) {
                return false;
              }
              if (!results[i].overflowed &&
                  results[i].value.raw != exacts[i].toInt()) {
                return false;
              }
            }
            return true;
          },
        ),
      );
    });
  });
}
