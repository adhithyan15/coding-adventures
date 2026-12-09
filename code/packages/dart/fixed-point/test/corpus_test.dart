/// Corpus tests for `coding_adventures_fixed_point`: the
/// versioned `cases.json` replay (39 vectors) against an
/// independent exact-integer oracle plus the public API.
///
/// The oracle below follows the reference test oracle's own
/// structure (floor/ceil brackets first, sign-picked
/// truncation, bracket-distance ties) rather than the
/// implementation's quotient/remainder adjustments, so the
/// two derivations stay independent. Warrant-model,
/// SAT-solver, and repository-PBT/fuzz-engine arms of the
/// reference suite have no Dart counterpart and are not
/// ported; the in-lane `pbt`/`fuzz` packages cover seeded
/// and hostile campaigns instead.
library;

import 'dart:convert';
import 'dart:io';

import 'package:coding_adventures_fixed_point/fixed_point.dart';
import 'package:test/test.dart';

final BigInt _scale = BigInt.from(65536);
final BigInt _i32Min = BigInt.from(-2147483648);
final BigInt _i32Max = BigInt.from(2147483647);
const List<String> _modes = [
  'TowardZero',
  'Floor',
  'Ceil',
  'NearestEven',
];

Map<String, dynamic> corpus() => jsonDecode(
      File('test/fixtures/cases.json').readAsStringSync(),
    ) as Map<String, dynamic>;

BigInt oracleRounded(BigInt n, BigInt d, String mode) {
  assert(d > BigInt.zero, 'oracle denominator normalized positive');
  final towardZero = n ~/ d;
  final remainder = n.remainder(d);
  final floor = remainder.isNegative ? towardZero - BigInt.one : towardZero;
  final ceil = remainder > BigInt.zero ? towardZero + BigInt.one : towardZero;
  switch (mode) {
    case 'TowardZero':
      return n.isNegative ? ceil : floor;
    case 'Floor':
      return floor;
    case 'Ceil':
      return ceil;
    case 'NearestEven':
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
    default:
      throw StateError('unknown mode $mode');
  }
}

(int? ok, Q16Error? error) oracleChecked(BigInt raw) {
  if (raw < _i32Min || raw > _i32Max) {
    return (null, Q16Error.overflow);
  }
  return (raw.toInt(), null);
}

SaturatingResult oracleSaturating(BigInt raw) {
  final overflowed = raw < _i32Min || raw > _i32Max;
  final bounded = raw < _i32Min
      ? _i32Min
      : raw > _i32Max
          ? _i32Max
          : raw;
  return SaturatingResult(
    value: Q16.fromRaw(bounded.toInt()),
    overflowed: overflowed,
  );
}

RoundingMode parseMode(String mode) => switch (mode) {
      'TowardZero' => RoundingMode.towardZero,
      'Floor' => RoundingMode.floor,
      'Ceil' => RoundingMode.ceil,
      'NearestEven' => RoundingMode.nearestEven,
      _ => throw StateError('unknown mode $mode'),
    };

Q16Error parseError(String name) => switch (name) {
      'Overflow' => Q16Error.overflow,
      'DivisionByZero' => Q16Error.divisionByZero,
      _ => throw StateError('unknown error $name'),
    };

/// Check one checked API result against the oracle pair and
/// the fixture `expected` object.
void checkChecked(
  Q16 Function() actual,
  (int? ok, Q16Error? error) oracle,
  Map<String, dynamic> expected,
  String context,
) {
  int? actualOk;
  Q16Error? actualError;
  try {
    actualOk = actual().raw;
  } on Q16Error catch (e) {
    actualError = e;
  }
  expect(actualOk, oracle.$1, reason: '$context oracle value');
  expect(actualError, oracle.$2, reason: '$context oracle error');
  if (expected.containsKey('ok_raw')) {
    expect(actualOk, expected['ok_raw'] as int,
        reason: '$context fixture value');
    expect(actualError, isNull);
  } else {
    expect(actualError, parseError(expected['error'] as String),
        reason: '$context fixture error');
    expect(actualOk, isNull);
  }
}

/// Check one saturated API result against the oracle value
/// and the fixture `expected` object.
void checkSaturated(
  SaturatingResult Function() actual,
  SaturatingResult oracle,
  Map<String, dynamic> expected,
  String context,
) {
  SaturatingResult? value;
  Q16Error? error;
  try {
    value = actual();
  } on Q16Error catch (e) {
    error = e;
  }
  if (expected.containsKey('error')) {
    expect(error, parseError(expected['error'] as String),
        reason: '$context fixture error');
    return;
  }
  expect(error, isNull, reason: '$context unexpected error');
  expect(value, oracle, reason: '$context oracle value');
  expect(value!.value.raw, expected['raw'] as int,
      reason: '$context fixture value');
  expect(value.overflowed, expected['overflowed'] as bool,
      reason: '$context fixture flag');
}

void main() {
  group('corpus', () {
    test('fixture schema and count are pinned', () {
      final fixture = corpus();
      expect(fixture['schema'], 'coding-adventures/fixed-point-q16-v1');
      expect(fixture['scale'], 65536);
      expect(fixture['raw_min'], -2147483648);
      expect(fixture['raw_max'], 2147483647);
      expect(
        (fixture['rounding_modes'] as List).cast<String>(),
        _modes,
      );
      final vectors = (fixture['vectors'] as List).cast<Map<String, dynamic>>();
      expect(fixture['vector_count'], vectors.length);
      expect(vectors.length, 39);
      final ids = <String>{};
      final operations = <String, int>{};
      for (final vector in vectors) {
        expect(ids.add(vector['id'] as String), isTrue, reason: 'duplicate id');
        final operation = vector['operation'] as String;
        operations[operation] = (operations[operation] ?? 0) + 1;
        final input = vector['input'] as Map<String, dynamic>;
        for (final field in ['raw', 'a_raw', 'b_raw', 'integer']) {
          if (input.containsKey(field)) {
            final value = input[field] as int;
            expect(
              value >= -2147483648 && value <= 2147483647,
              isTrue,
              reason: '$field out of i32 range',
            );
          }
        }
        if (['mul', 'div', 'to_integer'].contains(operation)) {
          final keys =
              ((vector['expected_by_mode'] as Map).keys.cast<String>()).toSet();
          expect(keys, _modes.toSet(), reason: '$operation mode set');
        }
      }
      expect(operations, {
        'add': 5,
        'div': 10,
        'from_integer': 7,
        'mul': 6,
        'sub': 4,
        'to_integer': 7,
      });
      for (final required in [
        'from-first-overflow-positive',
        'to-negative-half',
        'add-max-plus-one',
        'sub-min-minus-one',
        'mul-positive-half',
        'mul-negative-half',
        'mul-post-round-boundary',
        'div-zero-positive',
        'div-odd-tie',
        'div-negative-denominator',
        'div-min-denominator',
      ]) {
        expect(ids, contains(required));
      }
    });

    test('every vector matches the oracle and the public exports', () {
      final fixture = corpus();
      final vectors = (fixture['vectors'] as List).cast<Map<String, dynamic>>();
      var compared = 0;
      for (final vector in vectors) {
        final id = vector['id'] as String;
        final op = vector['operation'] as String;
        final input = vector['input'] as Map<String, dynamic>;
        switch (op) {
          case 'from_integer':
            final value = input['integer'] as int;
            final expected = vector['expected'] as Map<String, dynamic>;
            checkChecked(
              () => fromInteger(value),
              oracleChecked(BigInt.from(value) * _scale),
              expected,
              id,
            );
            compared += 1;
          case 'to_integer':
            final raw = input['raw'] as int;
            final byMode = vector['expected_by_mode'] as Map<String, dynamic>;
            for (final mode in _modes) {
              final actual = toInteger(Q16.fromRaw(raw), parseMode(mode));
              final oracle = oracleRounded(
                BigInt.from(raw),
                _scale,
                mode,
              ).toInt();
              expect(actual, oracle, reason: '$id / $mode oracle');
              expect(actual, byMode[mode] as int,
                  reason: '$id / $mode fixture');
              compared += 1;
            }
          case 'add':
            final a = BigInt.from(input['a_raw'] as int);
            final b = BigInt.from(input['b_raw'] as int);
            final expected = vector['expected'] as Map<String, dynamic>;
            checkChecked(
              () => checkedAdd(Q16.fromRaw(a.toInt()), Q16.fromRaw(b.toInt())),
              oracleChecked(a + b),
              expected['checked'] as Map<String, dynamic>,
              '$id checked',
            );
            checkSaturated(
              () => saturatingAdd(
                Q16.fromRaw(a.toInt()),
                Q16.fromRaw(b.toInt()),
              ),
              oracleSaturating(a + b),
              expected['saturated'] as Map<String, dynamic>,
              '$id saturated',
            );
            compared += 2;
          case 'sub':
            final a = BigInt.from(input['a_raw'] as int);
            final b = BigInt.from(input['b_raw'] as int);
            final expected = vector['expected'] as Map<String, dynamic>;
            checkChecked(
              () => checkedSub(Q16.fromRaw(a.toInt()), Q16.fromRaw(b.toInt())),
              oracleChecked(a - b),
              expected['checked'] as Map<String, dynamic>,
              '$id checked',
            );
            checkSaturated(
              () => saturatingSub(
                Q16.fromRaw(a.toInt()),
                Q16.fromRaw(b.toInt()),
              ),
              oracleSaturating(a - b),
              expected['saturated'] as Map<String, dynamic>,
              '$id saturated',
            );
            compared += 2;
          case 'mul':
            final a = BigInt.from(input['a_raw'] as int);
            final b = BigInt.from(input['b_raw'] as int);
            final byMode = vector['expected_by_mode'] as Map<String, dynamic>;
            for (final mode in _modes) {
              final exact = oracleRounded(a * b, _scale, mode);
              final expected = byMode[mode] as Map<String, dynamic>;
              checkChecked(
                () => checkedMul(
                  Q16.fromRaw(a.toInt()),
                  Q16.fromRaw(b.toInt()),
                  parseMode(mode),
                ),
                oracleChecked(exact),
                expected['checked'] as Map<String, dynamic>,
                '$id / $mode checked',
              );
              checkSaturated(
                () => saturatingMul(
                  Q16.fromRaw(a.toInt()),
                  Q16.fromRaw(b.toInt()),
                  parseMode(mode),
                ),
                oracleSaturating(exact),
                expected['saturated'] as Map<String, dynamic>,
                '$id / $mode saturated',
              );
              compared += 2;
            }
          case 'div':
            final a = BigInt.from(input['a_raw'] as int);
            final b = BigInt.from(input['b_raw'] as int);
            final byMode = vector['expected_by_mode'] as Map<String, dynamic>;
            for (final mode in _modes) {
              final expected = byMode[mode] as Map<String, dynamic>;
              if (b == BigInt.zero) {
                checkChecked(
                  () => checkedDiv(
                    Q16.fromRaw(a.toInt()),
                    Q16.fromRaw(b.toInt()),
                    parseMode(mode),
                  ),
                  (null, Q16Error.divisionByZero),
                  expected['checked'] as Map<String, dynamic>,
                  '$id / $mode checked',
                );
                checkSaturated(
                  () => saturatingDiv(
                    Q16.fromRaw(a.toInt()),
                    Q16.fromRaw(b.toInt()),
                    parseMode(mode),
                  ),
                  // Unused: the error arm returns first.
                  oracleSaturating(BigInt.zero),
                  expected['saturated'] as Map<String, dynamic>,
                  '$id / $mode saturated',
                );
              } else {
                final sign = b.isNegative ? -BigInt.one : BigInt.one;
                final exact = oracleRounded(a * _scale * sign, b.abs(), mode);
                checkChecked(
                  () => checkedDiv(
                    Q16.fromRaw(a.toInt()),
                    Q16.fromRaw(b.toInt()),
                    parseMode(mode),
                  ),
                  oracleChecked(exact),
                  expected['checked'] as Map<String, dynamic>,
                  '$id / $mode checked',
                );
                checkSaturated(
                  () => saturatingDiv(
                    Q16.fromRaw(a.toInt()),
                    Q16.fromRaw(b.toInt()),
                    parseMode(mode),
                  ),
                  oracleSaturating(exact),
                  expected['saturated'] as Map<String, dynamic>,
                  '$id / $mode saturated',
                );
              }
              compared += 2;
            }
          default:
            fail('unrecognized fixture operation $op');
        }
      }
      expect(compared, 7 + 10 * 4 * 2 + 5 * 2 + 4 * 2 + 6 * 4 * 2 + 7 * 4);
    });

    test('rounding boundaries discriminate tie policy', () {
      final fixture = corpus();
      final vectors = {
        for (final v
            in (fixture['vectors'] as List).cast<Map<String, dynamic>>())
          v['id'] as String: v
      };
      Map<String, dynamic> byMode(String id, String mode) =>
          (vectors[id]!['expected_by_mode'] as Map<String, dynamic>)[mode]
              as Map<String, dynamic>;
      expect(
        byMode('mul-positive-half', 'NearestEven')['checked'],
        {'error': 'Overflow'},
      );
      expect(
        byMode('mul-positive-half', 'Floor')['checked'],
        {'ok_raw': 2147483647},
      );
      expect(
        byMode('mul-negative-half', 'Floor')['checked'],
        {'error': 'Overflow'},
      );
      expect(
        byMode('mul-negative-half', 'NearestEven')['checked'],
        {'ok_raw': -2147483648},
      );
      expect(
        byMode('mul-post-round-boundary', 'Ceil')['saturated'],
        {'raw': 2147483647, 'overflowed': true},
      );
      expect(
        byMode('mul-post-round-boundary', 'NearestEven')['saturated'],
        {'raw': 2147483647, 'overflowed': false},
      );
    });
  });
}
