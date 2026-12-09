/// Edge tests for `coding_adventures_fixed_point`:
/// exact renderings, equality, the SAT boundary pairs,
/// rounding ties, and range gates.
library;

import 'package:coding_adventures_fixed_point/fixed_point.dart';
import 'package:test/test.dart';

const int _min = -2147483648;
const int _max = 2147483647;

void main() {
  group('edges', () {
    test('raw values check the i32 domain', () {
      expect(Q16.fromRaw(_min).raw, _min);
      expect(Q16.fromRaw(_max).raw, _max);
      for (final bad in [_min - 1, _max + 1, 1 << 40, -(1 << 40)]) {
        expect(() => Q16.fromRaw(bad), throwsA(isA<ArgumentError>()));
      }
    });

    test('values compare and render exactly', () {
      expect(Q16.fromRaw(65536), Q16.fromRaw(65536));
      expect(Q16.fromRaw(65536).hashCode, Q16.fromRaw(65536).hashCode);
      expect(Q16.fromRaw(65536) == Q16.fromRaw(65537), isFalse);
      expect(Q16.fromRaw(1) == 'not a q16', isFalse);
      expect('${Q16.fromRaw(65536)}', 'Q16 { raw: 65536 }');
      expect('${Q16.fromRaw(-1)}', 'Q16 { raw: -1 }');

      expect('${Q16Error.overflow}', 'Overflow');
      expect('${Q16Error.divisionByZero}', 'DivisionByZero');

      final saturated = SaturatingResult(
        value: Q16.fromRaw(5),
        overflowed: false,
      );
      expect(
        saturated,
        SaturatingResult(
          value: Q16.fromRaw(5),
          overflowed: false,
        ),
      );
      expect(
        saturated.hashCode,
        SaturatingResult(
          value: Q16.fromRaw(5),
          overflowed: false,
        ).hashCode,
      );
      expect(
        saturated ==
            SaturatingResult(
              value: Q16.fromRaw(6),
              overflowed: false,
            ),
        isFalse,
      );
      expect(
        saturated ==
            SaturatingResult(
              value: Q16.fromRaw(5),
              overflowed: true,
            ),
        isFalse,
      );
      expect(saturated == 'not saturated', isFalse);
      expect(
        '$saturated',
        'SaturatingResult { value: Q16 { raw: 5 }, overflowed: false }',
      );

      expect(const PureCapabilities(), const PureCapabilities());
      expect(
        const PureCapabilities().hashCode,
        const PureCapabilities().hashCode,
      );
      expect(const PureCapabilities() == 'not pure', isFalse);
      expect('${const PureCapabilities()}', 'PureCapabilities');
    });

    test('add sub boundaries match the exact oracle', () {
      final add = [
        (_max, 0, _max, false),
        (_min, 0, _min, false),
        (_max, 1, null, true),
        (_min, -1, null, true),
        (_min, _max, -1, false),
        (_max, _min, -1, false),
        (0, 0, 0, false),
      ];
      for (final (a, b, ok, _) in add) {
        if (ok == null) {
          expect(
            () => checkedAdd(Q16.fromRaw(a), Q16.fromRaw(b)),
            throwsA(Q16Error.overflow),
          );
        } else {
          expect(
            checkedAdd(Q16.fromRaw(a), Q16.fromRaw(b)).raw,
            ok,
          );
        }
      }
      // Saturated twins: (a, b, raw, overflowed).
      final addSat = [
        (_max, 0, _max, false),
        (_min, 0, _min, false),
        (_max, 1, _max, true),
        (_min, -1, _min, true),
        (_min, _max, -1, false),
        (_max, _min, -1, false),
        (0, 0, 0, false),
      ];
      for (final (a, b, raw, overflowed) in addSat) {
        final result = saturatingAdd(Q16.fromRaw(a), Q16.fromRaw(b));
        expect(result.value.raw, raw);
        expect(result.overflowed, overflowed);
      }

      final sub = [
        (_max, 0, _max, false),
        (_min, 0, _min, false),
        (_max, -1, null, true),
        (_min, 1, null, true),
        (_min, _min, 0, false),
        (_max, _max, 0, false),
        (0, 0, 0, false),
      ];
      for (final (a, b, ok, _) in sub) {
        if (ok == null) {
          expect(
            () => checkedSub(Q16.fromRaw(a), Q16.fromRaw(b)),
            throwsA(Q16Error.overflow),
          );
        } else {
          expect(
            checkedSub(Q16.fromRaw(a), Q16.fromRaw(b)).raw,
            ok,
          );
        }
      }
      final subSat = [
        (_max, 0, _max, false),
        (_min, 0, _min, false),
        (_max, -1, _max, true),
        (_min, 1, _min, true),
        (_min, _min, 0, false),
        (_max, _max, 0, false),
        (0, 0, 0, false),
      ];
      for (final (a, b, raw, overflowed) in subSat) {
        final result = saturatingSub(Q16.fromRaw(a), Q16.fromRaw(b));
        expect(result.value.raw, raw);
        expect(result.overflowed, overflowed);
      }
    });

    test('division sign corners behave exactly', () {
      // MIN / -1 is exactly 2^31: checked overflows, saturated clamps.
      expect(
        () => checkedDiv(
          Q16.fromRaw(_min),
          Q16.fromRaw(-1),
          RoundingMode.towardZero,
        ),
        throwsA(Q16Error.overflow),
      );
      final clamped = saturatingDiv(
        Q16.fromRaw(_min),
        Q16.fromRaw(-1),
        RoundingMode.towardZero,
      );
      expect(clamped.value.raw, _max);
      expect(clamped.overflowed, isTrue);
      // Zero dividend is exact zero in every mode.
      for (final mode in RoundingMode.values) {
        expect(
          checkedDiv(Q16.fromRaw(0), Q16.fromRaw(-7), mode).raw,
          0,
        );
      }
      // Zero divided by zero is still division by zero.
      expect(
        () => checkedDiv(
          Q16.fromRaw(0),
          Q16.fromRaw(0),
          RoundingMode.floor,
        ),
        throwsA(Q16Error.divisionByZero),
      );
      expect(
        () => saturatingDiv(
          Q16.fromRaw(0),
          Q16.fromRaw(0),
          RoundingMode.floor,
        ),
        throwsA(Q16Error.divisionByZero),
      );
    });

    test('integer conversion spans the exact range', () {
      // (2^31 - 1) / 65536 = 32767.9999...: only upward modes tip over.
      expect(toInteger(Q16.fromRaw(_max), RoundingMode.towardZero), 32767);
      expect(toInteger(Q16.fromRaw(_max), RoundingMode.floor), 32767);
      expect(toInteger(Q16.fromRaw(_max), RoundingMode.ceil), 32768);
      expect(toInteger(Q16.fromRaw(_max), RoundingMode.nearestEven), 32768);
      expect(toInteger(Q16.fromRaw(_min), RoundingMode.towardZero), -32768);
      expect(toInteger(Q16.fromRaw(_min), RoundingMode.floor), -32768);
      expect(toInteger(Q16.fromRaw(_min), RoundingMode.ceil), -32768);
      expect(toInteger(Q16.fromRaw(_min), RoundingMode.nearestEven), -32768);
    });

    test('ties break toward zero floor ceil and even', () {
      // +0.5 and -0.5.
      for (final mode in RoundingMode.values) {
        expect(
          toInteger(Q16.fromRaw(32768), mode),
          {'towardZero': 0, 'floor': 0, 'ceil': 1, 'nearestEven': 0}[mode.name],
        );
        expect(
          toInteger(Q16.fromRaw(-32768), mode),
          {
            'towardZero': 0,
            'floor': -1,
            'ceil': 0,
            'nearestEven': 0
          }[mode.name],
        );
        // +1.5 rounds up to the even 2; -1.5 rounds down to -2.
        expect(
          toInteger(Q16.fromRaw(98304), mode),
          {'towardZero': 1, 'floor': 1, 'ceil': 2, 'nearestEven': 2}[mode.name],
        );
        expect(
          toInteger(Q16.fromRaw(-98304), mode),
          {
            'towardZero': -1,
            'floor': -2,
            'ceil': -1,
            'nearestEven': -2
          }[mode.name],
        );
      }
    });

    test('integer domain admits 32767 and negates symmetric overflow', () {
      expect(fromInteger(32767).raw, 32767 * 65536);
      expect(
        () => fromInteger(32768),
        throwsA(Q16Error.overflow),
      );
      expect(fromInteger(-32768).raw, -2147483648);
      expect(
        () => fromInteger(-32769),
        throwsA(Q16Error.overflow),
      );
      // Beyond i32: the same overflow channel, not a new failure.
      expect(
        () => fromInteger(1 << 40),
        throwsA(Q16Error.overflow),
      );
      expect(fromInteger(0).raw, 0);
    });

    test('saturating division never clamps division by zero', () {
      for (final mode in RoundingMode.values) {
        expect(
          () => saturatingDiv(
            Q16.fromRaw(65536),
            Q16.fromRaw(0),
            mode,
          ),
          throwsA(Q16Error.divisionByZero),
        );
      }
    });
  });
}
