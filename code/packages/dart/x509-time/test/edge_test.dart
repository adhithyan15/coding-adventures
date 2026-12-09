/// Edge tests for `coding_adventures_x509_time`: every month,
/// field comparison outcomes, tag-class edges, century and
/// leap boundaries, and per-field error offsets in both
/// encodings.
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

X509TimeError _fails(X509Time Function() run) {
  try {
    run();
  } on X509TimeError catch (e) {
    return e;
  }
  fail('expected X509TimeError');
}

void main() {
  group('months', () {
    test('every month decodes its last valid day', () {
      for (final entry in [
        ('500131000000Z', 1, 31),
        ('000229000000Z', 2, 29),
        ('500331000000Z', 3, 31),
        ('500430000000Z', 4, 30),
        ('500531000000Z', 5, 31),
        ('500630000000Z', 6, 30),
        ('500731000000Z', 7, 31),
        ('500831000000Z', 8, 31),
        ('500930000000Z', 9, 30),
        ('501031000000Z', 10, 31),
        ('501130000000Z', 11, 30),
        ('501231000000Z', 12, 31),
      ]) {
        final time = _time(_utc(entry.$1));
        expect(time.month, entry.$2);
        expect(time.day, entry.$3);
      }
    });

    test('thirty-day months reject the 31st', () {
      for (final contents in [
        '500431000000Z',
        '500631000000Z',
        '500931000000Z',
        '501131000000Z',
      ]) {
        expect(
            _fails(() => _time(_utc(contents))).kind, const TimeInvalidDay());
      }
    });
  });

  group('comparison', () {
    test('each field decides in order both directions', () {
      final pairs = <(String, String)>[
        ('990101000000Z', '000101000000Z'),
        ('500101000000Z', '500201000000Z'),
        ('500101000000Z', '500102000000Z'),
        ('500101000000Z', '500101010000Z'),
        ('500101000000Z', '500101000100Z'),
        ('500101000000Z', '500101000001Z'),
      ];
      for (final pair in pairs) {
        final before = _time(_utc(pair.$1));
        final after = _time(_utc(pair.$2));
        expect(before.compareFields(after), lessThan(0));
        expect(after.compareFields(before), greaterThan(0));
      }
    });

    test('comparison ignores the encoding', () {
      final utc = _time(_utc('000101000000Z'));
      final generalized =
          decodeX509GeneralizedTime(_element(_generalized('20000101000000Z')));
      expect(utc.compareFields(generalized), 0);
      expect(utc, isNot(generalized));
    });
  });

  group('tags', () {
    test('non-universal tags fail both entry points', () {
      // Context-specific 24 with a GeneralizedTime-shaped body.
      final encoded =
          Uint8List.fromList([0x98, 15, ...'20500101000000Z'.codeUnits]);
      expect(_fails(() => _time(encoded)).kind, const TimeUnexpectedTag());
      expect(
          _fails(() => decodeX509GeneralizedTime(_element(encoded.toList())))
              .kind,
          const TimeUnexpectedTag());
    });

    test('high tag numbers are unexpected, not time', () {
      // Universal 55 (multi-byte tag) with a time-shaped body.
      final encoded =
          Uint8List.fromList([0x1f, 0x37, 15, ...'20500101000000Z'.codeUnits]);
      expect(_fails(() => _time(encoded)).kind, const TimeUnexpectedTag());
    });
  });

  group('boundaries', () {
    test('century pivots between 49 and 50', () {
      expect(_time(_utc('491231235959Z')).year, 2049);
      expect(_time(_utc('500101000000Z')).year, 1950);
    });

    test('century years obey the 400 rule', () {
      // Pre-2050 GeneralizedTime years use the OCSP entry point,
      // which skips the certificate-validity 2050 rule.
      X509Time ocsp(Uint8List encoded) =>
          decodeX509GeneralizedTime(_element(encoded.toList()));
      expect(ocsp(_generalized('20000229120000Z')).day, 29);
      expect(_fails(() => ocsp(_generalized('19000229120000Z'))).kind,
          const TimeInvalidDay());
    });

    test('year zero and the maximum year decode', () {
      final zero =
          decodeX509GeneralizedTime(_element(_generalized('00000101000000Z')));
      expect(zero.year, 0);
      expect(_time(_generalized('99991231235959Z')).year, 9999);
    });

    test('midnight and the last second decode', () {
      final midnight = _time(_utc('500101000000Z'));
      expect((midnight.hour, midnight.minute, midnight.second), (0, 0, 0));
      final last = _time(_utc('501231235959Z'));
      expect((last.hour, last.minute, last.second), (23, 59, 59));
    });
  });

  group('offsets', () {
    test('each utc field reports its own offset', () {
      final cases = <String, (X509TimeErrorKind, int)>{
        '50X101000000Z': (const TimeNonDigit(), 4),
        '501X01000000Z': (const TimeNonDigit(), 5),
        '501301000000Z': (const TimeInvalidMonth(), 4),
        '500132000000Z': (const TimeInvalidDay(), 6),
        '500101250000Z': (const TimeInvalidHour(), 8),
        '500101006100Z': (const TimeInvalidMinute(), 10),
        '500101000061Z': (const TimeInvalidSecond(), 12),
        '500101000000z': (const TimeMissingZulu(), 14),
      };
      cases.forEach((contents, expected) {
        final error = _fails(() => _time(_utc(contents)));
        expect(error.kind, expected.$1);
        expect(error.offset, expected.$2);
      });
    });

    test('each generalized field reports its own offset', () {
      final cases = <String, (X509TimeErrorKind, int)>{
        '2050010100000AZ': (const TimeNonDigit(), 15),
        '20501301000000Z': (const TimeInvalidMonth(), 6),
        '20500132000000Z': (const TimeInvalidDay(), 8),
        '20500101250000Z': (const TimeInvalidHour(), 10),
        '20500101006100Z': (const TimeInvalidMinute(), 12),
        '20500101000061Z': (const TimeInvalidSecond(), 14),
        '20500101000000z': (const TimeMissingZulu(), 16),
      };
      cases.forEach((contents, expected) {
        final error = _fails(() => _time(_generalized(contents)));
        expect(error.kind, expected.$1);
        expect(error.offset, expected.$2);
      });
    });

    test('year digits report their positions', () {
      final utcError = _fails(() => _time(_utc('5X0101000000Z')));
      expect(utcError.kind, const TimeNonDigit());
      expect(utcError.offset, 3);
      final generalizedError =
          _fails(() => _time(_generalized('205X0101000000Z')));
      expect(generalizedError.kind, const TimeNonDigit());
      expect(generalizedError.offset, 5);
    });

    test('short bodies report the value offset', () {
      final shortUtc =
          Uint8List.fromList([0x17, 11, ...'5001010000Z'.codeUnits]);
      final utcError = _fails(() => _time(shortUtc));
      expect(utcError.kind, const TimeInvalidLength());
      expect(utcError.offset, 2);
    });
  });
}
