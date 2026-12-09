/// Mirror tests for `coding_adventures_x509_time`: every
/// reference test transcribed, plus equality and exact
/// rendering coverage for each kind, the error wrapper, the
/// value, and field comparison.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_time/x509_time.dart';
import 'package:test/test.dart';

Asn1Element _element(List<int> encoded) {
  final decoder = Asn1Decoder();
  return decoder.decodeExact(Uint8List.fromList(encoded));
}

Uint8List _utc(String contents) =>
    Uint8List.fromList([0x17, 13, ...contents.codeUnits]);

Uint8List _generalized(String contents) =>
    Uint8List.fromList([0x18, 15, ...contents.codeUnits]);

X509Time _time(Uint8List encoded) => decodeX509Time(_element(encoded.toList()));

X509Time _generalizedTime(Uint8List encoded) =>
    decodeX509GeneralizedTime(_element(encoded.toList()));

X509TimeError _fails(X509Time Function() run) {
  try {
    run();
  } on X509TimeError catch (e) {
    return e;
  }
  fail('expected X509TimeError');
}

void main() {
  group('reference mirrors', () {
    test('utc time resolves the fixed rfc 5280 century', () {
      for (final entry in [
        ('500101000000Z', 1950),
        ('991231235959Z', 1999),
        ('000101000000Z', 2000),
        ('491231235959Z', 2049),
      ]) {
        final time = _time(_utc(entry.$1));
        expect(time.encoding, X509TimeEncoding.utcTime);
        expect(time.year, entry.$2);
      }
    });

    test('generalized time starts at 2050 and reaches 9999', () {
      for (final entry in [
        ('20500101000000Z', 2050),
        ('99991231235959Z', 9999),
      ]) {
        final time = _time(_generalized(entry.$1));
        expect(time.encoding, X509TimeEncoding.generalizedTime);
        expect(time.year, entry.$2);
      }

      expect(_fails(() => _time(_generalized('20491231235959Z'))).kind,
          const TimeGeneralizedTimeBefore2050());
    });

    test('generalized time syntax accepts present day ocsp years', () {
      for (final entry in [
        ('00000229000000Z', 0),
        ('19500101000000Z', 1950),
        ('20261024115654Z', 2026),
        ('20491231235959Z', 2049),
        ('20500101000000Z', 2050),
        ('99991231235959Z', 9999),
      ]) {
        final time = _generalizedTime(_generalized(entry.$1));
        expect(time.encoding, X509TimeEncoding.generalizedTime);
        expect(time.year, entry.$2);
      }

      expect(_fails(() => _time(_generalized('20261024115654Z'))).kind,
          const TimeGeneralizedTimeBefore2050());
    });

    test('generalized time syntax remains tag and shape strict', () {
      final cases = <Uint8List, X509TimeErrorKind>{
        _utc('261024115654Z'): const TimeUnexpectedTag(),
        Uint8List.fromList([0x38, 15, ...'20261024115654Z'.codeUnits]):
            const TimeUnexpectedTag(),
        Uint8List.fromList([0x18, 17, ...'20261024115654.1Z'.codeUnits]):
            const TimeInvalidLength(),
        _generalized('20261024115654z'): const TimeMissingZulu(),
        _generalized('20260229115654Z'): const TimeInvalidDay(),
      };
      cases.forEach((encoded, expected) {
        expect(_fails(() => _generalizedTime(encoded)).kind, expected);
      });
    });

    test('calendar validation uses gregorian leap rules', () {
      for (final encoded in [
        _utc('960229120000Z'),
        _utc('000229120000Z'),
        _generalized('24000229120000Z'),
      ]) {
        expect(_time(encoded).day, 29);
      }

      for (final encoded in [
        _utc('990229120000Z'),
        _generalized('21000229120000Z'),
      ]) {
        expect(_fails(() => _time(encoded)).kind, const TimeInvalidDay());
      }
    });

    test('calendar fields are exposed without a clock or epoch', () {
      final time = _time(_generalized('24000229123456Z'));
      expect(time.year, 2400);
      expect(time.month, 2);
      expect(time.day, 29);
      expect(time.hour, 12);
      expect(time.minute, 34);
      expect(time.second, 56);
    });

    test('every calendar field rejects its closed upper or lower boundary', () {
      final cases = <Uint8List, X509TimeErrorKind>{
        _utc('500001000000Z'): const TimeInvalidMonth(),
        _utc('501301000000Z'): const TimeInvalidMonth(),
        _utc('500100000000Z'): const TimeInvalidDay(),
        _utc('500431000000Z'): const TimeInvalidDay(),
        _utc('500101240000Z'): const TimeInvalidHour(),
        _utc('500101006000Z'): const TimeInvalidMinute(),
        _utc('500101000060Z'): const TimeInvalidSecond(),
      };
      cases.forEach((encoded, expected) {
        expect(_fails(() => _time(encoded)).kind, expected);
      });
    });

    test('exact tags and primitive form are required', () {
      for (final encoded in [
        Uint8List.fromList([0x16, 13, ...'500101000000Z'.codeUnits]),
        Uint8List.fromList([0x37, 13, ...'500101000000Z'.codeUnits]),
        Uint8List.fromList([0x38, 15, ...'20500101000000Z'.codeUnits]),
      ]) {
        expect(_fails(() => _time(encoded)).kind, const TimeUnexpectedTag());
      }
    });

    test('alternate ber and non profile spellings are rejected', () {
      final cases = <Uint8List, X509TimeErrorKind>{
        Uint8List.fromList([0x17, 11, ...'5001010000Z'.codeUnits]):
            const TimeInvalidLength(),
        Uint8List.fromList([0x17, 13, ...'500101000000z'.codeUnits]):
            const TimeMissingZulu(),
        Uint8List.fromList([0x17, 13, ...'500101000000+'.codeUnits]):
            const TimeMissingZulu(),
        Uint8List.fromList([0x18, 17, ...'20500101000000.1Z'.codeUnits]):
            const TimeInvalidLength(),
        Uint8List.fromList([0x18, 15, ...'2050010100000AZ'.codeUnits]):
            const TimeNonDigit(),
      };
      cases.forEach((encoded, expected) {
        expect(_fails(() => _time(encoded)).kind, expected);
      });
    });

    test('ordering compares only validated calendar fields', () {
      final before = _time(_utc('491231235959Z'));
      final after = _time(_generalized('20500101000000Z'));
      expect(before.compareFields(after), lessThan(0));
      expect(after.compareFields(before), greaterThan(0));
      expect(before.compareFields(before), 0);
    });

    test('errors are redacted and point to the local field', () {
      final error = _fails(() => _time(_utc('50X101000000Z')));
      expect(error.kind, const TimeNonDigit());
      expect(error.offset, 4);
      expect(error.toString(), isNot(contains('50X101')));
    });

    test('the first invalid field wins', () {
      final error = _fails(() => _time(_utc('50130000000XZ')));
      expect(error.kind, const TimeInvalidMonth());
      expect(error.offset, 4);
    });
  });

  group('kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <X509TimeErrorKind, String>{
        const TimeUnexpectedTag(): 'UnexpectedTag',
        const TimeInvalidLength(): 'InvalidLength',
        const TimeMissingZulu(): 'MissingZulu',
        const TimeNonDigit(): 'NonDigit',
        const TimeGeneralizedTimeBefore2050(): 'GeneralizedTimeBefore2050',
        const TimeInvalidMonth(): 'InvalidMonth',
        const TimeInvalidDay(): 'InvalidDay',
        const TimeInvalidHour(): 'InvalidHour',
        const TimeInvalidMinute(): 'InvalidMinute',
        const TimeInvalidSecond(): 'InvalidSecond',
      };
      cases.forEach((kind, name) {
        expect(X509TimeError(kind, 4).toString(),
            'X.509 time error $name at byte 4');
      });
    });

    test('equality and hash codes follow the variant', () {
      const all = [
        TimeUnexpectedTag(),
        TimeInvalidLength(),
        TimeMissingZulu(),
        TimeNonDigit(),
        TimeGeneralizedTimeBefore2050(),
        TimeInvalidMonth(),
        TimeInvalidDay(),
        TimeInvalidHour(),
        TimeInvalidMinute(),
        TimeInvalidSecond(),
      ];
      for (var i = 0; i < all.length; i++) {
        for (var j = 0; j < all.length; j++) {
          expect(all[i] == all[j], i == j);
        }
        expect(all[i].hashCode, all[i].hashCode);
      }
      for (final kind in all) {
        expect(kind == 'x', isFalse);
      }
      expect({for (final kind in all) kind.hashCode}.length, 10);
      expect(
          X509TimeError(const TimeNonDigit(), 4) ==
              X509TimeError(const TimeNonDigit(), 4),
          isTrue);
      expect(X509TimeError(const TimeNonDigit(), 4).hashCode,
          X509TimeError(const TimeNonDigit(), 4).hashCode);
      expect(
          X509TimeError(const TimeNonDigit(), 4) ==
              X509TimeError(const TimeNonDigit(), 5),
          isFalse);
      expect(
          X509TimeError(const TimeNonDigit(), 4) ==
              X509TimeError(const TimeInvalidDay(), 4),
          isFalse);
      expect(X509TimeError(const TimeNonDigit(), 4) == 'x', isFalse);
    });
  });

  group('values', () {
    test('rendering matches the reference derived Debug', () {
      final time = _time(_generalized('24000229123456Z'));
      expect(time.toString(),
          'X509Time { encoding: GeneralizedTime, year: 2400, month: 2, day: 29, hour: 12, minute: 34, second: 56 }');
      final utc = _time(_utc('500101000000Z'));
      expect(utc.toString(),
          'X509Time { encoding: UtcTime, year: 1950, month: 1, day: 1, hour: 0, minute: 0, second: 0 }');
    });

    test('equality follows every field', () {
      final base = _time(_generalized('24000229123456Z'));
      expect(base, _time(_generalized('24000229123456Z')));
      expect(base.hashCode, _time(_generalized('24000229123456Z')).hashCode);
      // Same fields, UTC spelling: encoding differs.
      expect(_time(_utc('000101000000Z')),
          isNot(_generalizedTime(_generalized('20000101000000Z'))));
      expect(base, isNot(_time(_generalized('24040229123456Z'))));
      expect(base, isNot(_time(_generalized('24000329123456Z'))));
      expect(base, isNot(_time(_generalized('24000228123456Z'))));
      expect(base, isNot(_time(_generalized('24000229113456Z'))));
      expect(base, isNot(_time(_generalized('24000229123356Z'))));
      expect(base, isNot(_time(_generalized('24000229123455Z'))));
      expect(base == 'x', isFalse);
    });
  });
}
