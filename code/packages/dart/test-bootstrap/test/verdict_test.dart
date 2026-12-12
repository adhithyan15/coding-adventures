/// Unit tests for the verdict core, IEEE-754 float64 bit equality,
/// native-to-TFV normalization, and closed 15-ID failure vocabulary.
library;

import 'dart:typed_data';

import 'package:coding_adventures_test_bootstrap/test_bootstrap.dart';
import 'package:test/test.dart' hide expect;

void main() {
  group('IEEE-754 float64 canonicalization & bit conversions', () {
    test('round-trips special doubles cleanly', () {
      final posZeroBits = doubleToF64Bits(0.0);
      final negZeroBits = doubleToF64Bits(-0.0);
      expect(posZeroBits).toBe(BigInt.zero);
      expect(negZeroBits).toBe(BigInt.parse('8000000000000000', radix: 16));
      expect(f64BitsToDouble(negZeroBits).isNegative).toBeTruthy();

      final infBits = doubleToF64Bits(double.infinity);
      expect(f64BitsToDouble(infBits)).toBe(double.infinity);

      final nanBits = doubleToF64Bits(double.nan);
      expect(canonicalF64(nanBits)).toBe(canonicalNanBits);
      expect(
        canonicalF64(BigInt.parse('fff0000000000001', radix: 16)),
      ).toBe(canonicalNanBits);
    });
  });

  group('valuesEqual, deepEqual, and errorIs', () {
    test('covers all 8 kinds and cross-kind non-equality', () {
      expect(valuesEqual(const TfvNull(), const TfvNull())).toBeTruthy();
      expect(valuesEqual(const TfvNull(), const TfvBool(false))).toBeFalsy();
      expect(valuesEqual(const TfvBool(true), const TfvBool(true)))
          .toBeTruthy();
      expect(valuesEqual(const TfvBool(true), const TfvBool(false)))
          .toBeFalsy();
      expect(valuesEqual(TfvInt(BigInt.one), TfvInt(BigInt.one))).toBeTruthy();
      expect(valuesEqual(TfvInt(BigInt.one), TfvF64(doubleToF64Bits(1.0))))
          .toBeFalsy();

      expect(
        valuesEqual(
          TfvBytes(Uint8List.fromList([1, 2])),
          TfvBytes(Uint8List.fromList([1, 2])),
        ),
      ).toBeTruthy();
      expect(
        valuesEqual(
          TfvBytes(Uint8List.fromList([1, 2])),
          TfvBytes(Uint8List.fromList([1, 3])),
        ),
      ).toBeFalsy();
      expect(
        valuesEqual(
          TfvBytes(Uint8List.fromList([1])),
          TfvBytes(Uint8List.fromList([1, 2])),
        ),
      ).toBeFalsy();
      expect(
        valuesEqual(
          TfvBytes(Uint8List.fromList([0x61])),
          const TfvText('a'),
        ),
      ).toBeFalsy();

      expect(valuesEqual(const TfvText('hi'), const TfvText('hi')))
          .toBeTruthy();
      expect(valuesEqual(const TfvText('hi'), const TfvText('bye')))
          .toBeFalsy();

      expect(
        valuesEqual(
          TfvList([TfvInt(BigInt.one)]),
          TfvList([TfvInt(BigInt.one), TfvInt(BigInt.two)]),
        ),
      ).toBeFalsy();
      expect(
        valuesEqual(
          TfvList([TfvInt(BigInt.one)]),
          TfvList([TfvInt(BigInt.two)]),
        ),
      ).toBeFalsy();

      expect(
        valuesEqual(
          TfvMap([
            (const TfvText('a'), TfvInt(BigInt.one)),
            (const TfvText('b'), TfvInt(BigInt.two)),
          ]),
          TfvMap([
            (const TfvText('b'), TfvInt(BigInt.two)),
            (const TfvText('a'), TfvInt(BigInt.one)),
          ]),
        ),
      ).toBeTruthy();
      expect(
        valuesEqual(
          TfvMap([(const TfvText('a'), TfvInt(BigInt.one))]),
          TfvMap([
            (const TfvText('a'), TfvInt(BigInt.one)),
            (const TfvText('b'), TfvInt(BigInt.two))
          ]),
        ),
      ).toBeFalsy();
      expect(
        valuesEqual(
          TfvMap([(const TfvText('a'), TfvInt(BigInt.one))]),
          TfvMap([(const TfvText('a'), TfvInt(BigInt.two))]),
        ),
      ).toBeFalsy();
    });

    test(
        'deepEqual and errorIs return expected Verdict values and TFV messages',
        () {
      expect(deepEqual(const TfvBool(true), const TfvBool(true)))
          .toBe(const Pass());
      final diff = deepEqual(const TfvBool(false), const TfvBool(true));
      expect(diff == const Fail(fidNotDeepEqual, 'expected T, got F'))
          .toBeTruthy();

      expect(errorIs('E1', 'E1')).toBe(const Pass());
      expect(
        errorIs(null, 'E1') ==
            const Fail(fidNoError, 'expected error "E1", none raised'),
      ).toBeTruthy();
      expect(
        errorIs('E2', 'E1') ==
            const Fail(fidWrongError, 'expected error "E1", got "E2"'),
      ).toBeTruthy();
    });
  });

  group('toValue normalization & Value/Verdict metadata', () {
    test('normalizes primitives, Uint8List before List, Set, Map, and cycles',
        () {
      expect(encodeValue(toValue(null))).toBe('N');
      expect(encodeValue(toValue(const TfvNull()))).toBe('N');
      expect(encodeValue(toValue(true))).toBe('T');
      expect(encodeValue(toValue(42))).toBe('I42');
      expect(encodeValue(toValue(BigInt.from(-9)))).toBe('I-9');
      expect(encodeValue(toValue(1.0))).toBe('D3ff0000000000000');
      expect(encodeValue(toValue(Uint8List.fromList([0xab])))).toBe('Xab');
      expect(encodeValue(toValue('hi'))).toBe('S6869');
      expect(encodeValue(toValue([1, 2]))).toBe('L2 I1 I2');
      expect(encodeValue(toValue({1}))).toBe('L1 I1');
      expect(encodeValue(toValue({'k': 3}))).toBe('M1 S6b I3');
      expect(encodeValue(toValue(const Duration(seconds: 1)))).toContain('S');

      final cyclicList = <Object?>[];
      cyclicList.add(cyclicList);
      final cyclicListVal = toValue(cyclicList) as TfvList;
      expect((cyclicListVal.items[0] as TfvText).value).toBe('[Circular]');

      final cyclicSet = <Object?>{};
      cyclicSet.add(cyclicSet);
      final cyclicSetVal = toValue(cyclicSet) as TfvList;
      expect((cyclicSetVal.items[0] as TfvText).value).toBe('[Circular]');

      final cyclicMap = <String, Object?>{};
      cyclicMap['self'] = cyclicMap;
      final cyclicMapVal = toValue(cyclicMap) as TfvMap;
      expect((cyclicMapVal.entries[0].$2 as TfvText).value).toBe('[Circular]');
    });

    test('Verdict and TfvValue equality, hashCode, and toString', () {
      const p1 = Pass();
      const p2 = Pass();
      const f1 = Fail(fidPanic, 'boom');
      const f2 = Fail(fidPanic, 'boom');
      expect(p1 == p2).toBeTruthy();
      expect(p1.hashCode).toBe(p2.hashCode);
      expect(p1.toString()).toBe('Pass()');
      expect(f1 == f2).toBeTruthy();
      expect(f1.hashCode).toBe(f2.hashCode);
      expect(f1.toString()).toBe('Fail(panic, boom)');

      expect(const TfvNull().toString()).toBe('TfvNull()');
      expect(const TfvBool(true).toString()).toBe('TfvBool(true)');
      expect(TfvInt(BigInt.one).toString()).toBe('TfvInt(1)');
      expect(TfvF64(BigInt.zero).toString()).toBe('TfvF64(0x0000000000000000)');
      expect(TfvBytes(Uint8List(0)).toString()).toBe('TfvBytes(len=0)');
      expect(const TfvText('a').toString()).toBe('TfvText(a)');
      expect(const TfvList([]).toString()).toBe('TfvList(len=0)');
      expect(const TfvMap([]).toString()).toBe('TfvMap(len=0)');
    });

    test('enforces closed 15-ID failure vocabulary', () {
      expect(allRegisteredFailureIds.length).toBe(15);
      for (final id in allRegisteredFailureIds) {
        expect(isRegisteredFailureId(id)).toBeTruthy();
      }
      for (final bad in [
        '',
        'PANIC',
        'panic ',
        'not-registered',
        'p\u0430nic',
      ]) {
        expect(isRegisteredFailureId(bad)).toBeFalsy();
      }
    });
  });
}
