/// Mirror tests for `coding_adventures_x509_validity`: every
/// reference test transcribed, plus rendering and equality
/// coverage for each kind (including payload combinations only
/// reachable by direct construction), the error wrapper, and
/// the value.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;
import 'package:coding_adventures_x509_time/x509_time.dart' as time;
import 'package:coding_adventures_x509_validity/x509_validity.dart';
import 'package:test/test.dart';

Uint8List _utc(String contents) =>
    Uint8List.fromList([0x17, 13, ...contents.codeUnits]);

Uint8List _generalized(String contents) =>
    Uint8List.fromList([0x18, 15, ...contents.codeUnits]);

Uint8List _sequence(List<Uint8List> fields) {
  final flat = [for (final field in fields) ...field];
  assert(flat.length < 128);
  return Uint8List.fromList([0x30, flat.length, ...flat]);
}

X509Validity _decode(Uint8List encoded) {
  final decoder = Asn1Decoder();
  final root = decoder.decodeExact(encoded);
  return decodeX509Validity(decoder, root);
}

X509ValidityError _fails(Uint8List encoded) {
  try {
    _decode(encoded);
  } on X509ValidityError catch (e) {
    return e;
  }
  fail('expected X509ValidityError');
}

time.X509Time _time(Uint8List encoded) {
  final decoder = Asn1Decoder();
  final root = decoder.decodeExact(encoded);
  return time.decodeX509Time(root);
}

void main() {
  group('reference mirrors', () {
    test('decodes utc generalized and mixed endpoints', () {
      for (final encoded in [
        _sequence([_utc('500101000000Z'), _utc('491231235959Z')]),
        _sequence([
          _generalized('20500101000000Z'),
          _generalized('24001231235959Z'),
        ]),
        _sequence([_utc('491231235959Z'), _generalized('20500101000000Z')]),
      ]) {
        expect(_decode(encoded).notBefore.year, greaterThanOrEqualTo(1950));
      }
    });

    test('classification is inclusive at both endpoints', () {
      final validity =
          _decode(_sequence([_utc('240101000000Z'), _utc('241231235959Z')]));

      expect(validity.notBefore, _time(_utc('240101000000Z')));
      expect(validity.notAfter, _time(_utc('241231235959Z')));

      for (final observed in [_utc('240101000000Z'), _utc('241231235959Z')]) {
        expect(validity.classify(_time(observed)), X509ValidityStatus.valid);
      }
      expect(validity.classify(_time(_utc('231231235959Z'))),
          X509ValidityStatus.notYetValid);
      expect(validity.classify(_time(_utc('250101000000Z'))),
          X509ValidityStatus.expired);
    });

    test('equal endpoints form one inclusive instant', () {
      final validity = _decode(_sequence([
        _generalized('20500101000000Z'),
        _generalized('20500101000000Z'),
      ]));
      expect(validity.classify(_time(_generalized('20500101000000Z'))),
          X509ValidityStatus.valid);
    });

    test('inverted ranges fail closed', () {
      final encoded = _sequence([_utc('250101000000Z'), _utc('240101000000Z')]);
      expect(_fails(encoded).kind, const InvertedRange());
    });

    test('root must be a constructed universal sequence', () {
      for (final encoded in [
        Uint8List.fromList([0x10, 0]),
        Uint8List.fromList([0x31, 0]),
      ]) {
        expect(_fails(encoded).kind,
            const ValidityStructure(Asn1ErrorKind.unexpectedTag));
      }
    });

    test('exactly two fields are required', () {
      expect(_fails(_sequence([])).kind, const MissingNotBefore());
      expect(_fails(_sequence([_utc('240101000000Z')])).kind,
          const MissingNotAfter());
      expect(
          _fails(_sequence([
            _utc('240101000000Z'),
            _utc('250101000000Z'),
            _utc('260101000000Z'),
          ])).kind,
          const ValidityTrailingElement());
    });

    test('malformed times are attributed to their field', () {
      final invalidBefore =
          _sequence([_utc('240001000000Z'), _utc('250101000000Z')]);
      expect(_fails(invalidBefore).kind,
          const InvalidNotBefore(time.TimeInvalidMonth()));

      final invalidAfter =
          _sequence([_utc('240101000000Z'), _utc('250101000060Z')]);
      expect(_fails(invalidAfter).kind,
          const InvalidNotAfter(time.TimeInvalidSecond()));
    });

    test('shared decoder depth and element limits are enforced', () {
      final encoded = _sequence([_utc('240101000000Z'), _utc('250101000000Z')]);

      X509ValidityError failsWith(Asn1Limits limits) {
        final decoder = Asn1Decoder(limits);
        final root = decoder.decodeExact(encoded);
        try {
          decodeX509Validity(decoder, root);
        } on X509ValidityError catch (e) {
          return e;
        }
        fail('expected X509ValidityError');
      }

      final depthError = failsWith(Asn1Limits(maxDepth: 1));
      expect(depthError.kind,
          const ValidityStructure(Asn1ErrorKind.depthLimitExceeded));

      final elementError = failsWith(Asn1Limits(maxTotalElements: 2));
      expect(elementError.kind,
          const ValidityStructure(Asn1ErrorKind.elementLimitExceeded));
      expect(elementError.offset, 17);
    });

    test('child framing offsets are local to the whole validity element', () {
      for (final encoded in [
        _sequence([
          Uint8List.fromList([0x17, 13, 0x32])
        ]),
        _sequence([
          _utc('240101000000Z'),
          Uint8List.fromList([0x17, 13, 0x32]),
        ]),
      ]) {
        final error = _fails(encoded);
        final kind = error.kind;
        expect(kind is ValidityStructure, isTrue);
        expect((kind as ValidityStructure).kind, Asn1ErrorKind.framing);
        expect(error.offset, encoded.length);
      }
    });

    test('errors are redacted and offsets are local to the validity element',
        () {
      final encoded = _sequence([_utc('240101000000Z'), _utc('25X101000000Z')]);
      final error = _fails(encoded);
      expect(error.kind, const InvalidNotAfter(time.TimeNonDigit()));
      expect(error.offset, 21);
      expect(error.toString(), isNot(contains('25X101')));
    });
  });

  group('kinds', () {
    test('renderings carry the reference Display text', () {
      final timeCases = <time.X509TimeErrorKind, String>{
        const time.TimeUnexpectedTag(): 'UnexpectedTag',
        const time.TimeInvalidLength(): 'InvalidLength',
        const time.TimeMissingZulu(): 'MissingZulu',
        const time.TimeNonDigit(): 'NonDigit',
        const time.TimeGeneralizedTimeBefore2050(): 'GeneralizedTimeBefore2050',
        const time.TimeInvalidMonth(): 'InvalidMonth',
        const time.TimeInvalidDay(): 'InvalidDay',
        const time.TimeInvalidHour(): 'InvalidHour',
        const time.TimeInvalidMinute(): 'InvalidMinute',
        const time.TimeInvalidSecond(): 'InvalidSecond',
      };
      timeCases.forEach((payload, name) {
        expect(X509ValidityError(InvalidNotBefore(payload), 7).toString(),
            'X.509 validity error InvalidNotBefore($name) at byte 7');
        expect(X509ValidityError(InvalidNotAfter(payload), 7).toString(),
            'X.509 validity error InvalidNotAfter($name) at byte 7');
      });
      final cases = <X509ValidityErrorKind, String>{
        const ValidityStructure(Asn1ErrorKind.unexpectedTag):
            'X.509 validity error Structure(UnexpectedTag) at byte 7',
        ValidityStructure(Asn1ErrorKind.framing, DerErrorKind.trailingData):
            'X.509 validity error Structure(Framing(TrailingData)) at byte 7',
        const ValidityStructure(Asn1ErrorKind.framing):
            'X.509 validity error Structure(Framing) at byte 7',
        const MissingNotBefore():
            'X.509 validity error MissingNotBefore at byte 7',
        const MissingNotAfter():
            'X.509 validity error MissingNotAfter at byte 7',
        const ValidityTrailingElement():
            'X.509 validity error TrailingElement at byte 7',
        const InvertedRange(): 'X.509 validity error InvertedRange at byte 7',
      };
      cases.forEach((kind, rendering) {
        expect(X509ValidityError(kind, 7).toString(), rendering);
      });
    });

    test('equality and hash codes follow the payload', () {
      expect(const ValidityStructure(Asn1ErrorKind.unexpectedTag),
          const ValidityStructure(Asn1ErrorKind.unexpectedTag));
      expect(const ValidityStructure(Asn1ErrorKind.unexpectedTag).hashCode,
          const ValidityStructure(Asn1ErrorKind.unexpectedTag).hashCode);
      expect(const ValidityStructure(Asn1ErrorKind.unexpectedTag),
          isNot(const ValidityStructure(Asn1ErrorKind.nonEmptyNull)));
      expect(
          ValidityStructure(Asn1ErrorKind.framing, DerErrorKind.trailingData),
          isNot(ValidityStructure(
              Asn1ErrorKind.framing, DerErrorKind.inputLimitExceeded)));
      expect(const ValidityStructure(Asn1ErrorKind.unexpectedTag),
          isNot(const MissingNotBefore()));
      expect(const MissingNotBefore(), const MissingNotBefore());
      expect(
          const MissingNotBefore().hashCode, const MissingNotBefore().hashCode);
      expect(const MissingNotAfter(), const MissingNotAfter());
      expect(
          const MissingNotAfter().hashCode, const MissingNotAfter().hashCode);
      expect(const ValidityTrailingElement(), const ValidityTrailingElement());
      expect(const ValidityTrailingElement().hashCode,
          const ValidityTrailingElement().hashCode);
      expect(const InvalidNotBefore(time.TimeInvalidMonth()),
          const InvalidNotBefore(time.TimeInvalidMonth()));
      expect(const InvalidNotBefore(time.TimeInvalidMonth()).hashCode,
          const InvalidNotBefore(time.TimeInvalidMonth()).hashCode);
      expect(const InvalidNotBefore(time.TimeInvalidMonth()),
          isNot(const InvalidNotBefore(time.TimeInvalidDay())));
      expect(const InvalidNotAfter(time.TimeInvalidSecond()),
          const InvalidNotAfter(time.TimeInvalidSecond()));
      expect(const InvalidNotAfter(time.TimeInvalidSecond()).hashCode,
          const InvalidNotAfter(time.TimeInvalidSecond()).hashCode);
      expect(const InvalidNotAfter(time.TimeInvalidSecond()),
          isNot(const InvalidNotAfter(time.TimeInvalidDay())));
      expect(const InvalidNotBefore(time.TimeInvalidMonth()),
          isNot(const MissingNotBefore()));
      expect(const InvalidNotAfter(time.TimeInvalidSecond()),
          isNot(const MissingNotBefore()));
      expect(const InvertedRange(), const InvertedRange());
      expect(const InvertedRange().hashCode, const InvertedRange().hashCode);
      expect(const MissingNotBefore(), isNot(const MissingNotAfter()));
      expect(const MissingNotAfter(), isNot(const MissingNotBefore()));
      expect(const ValidityTrailingElement(), isNot(const InvertedRange()));
      expect(const InvertedRange(), isNot(const ValidityTrailingElement()));
      expect(const MissingNotBefore(), isNot('x'));
      expect(
          X509ValidityError(const MissingNotBefore(), 2) ==
              X509ValidityError(const MissingNotBefore(), 2),
          isTrue);
      expect(X509ValidityError(const MissingNotBefore(), 2).hashCode,
          X509ValidityError(const MissingNotBefore(), 2).hashCode);
      expect(
          X509ValidityError(const MissingNotBefore(), 2) ==
              X509ValidityError(const MissingNotBefore(), 3),
          isFalse);
      expect(
          X509ValidityError(const MissingNotBefore(), 2) ==
              X509ValidityError(const MissingNotAfter(), 2),
          isFalse);
      expect(X509ValidityError(const MissingNotBefore(), 2) == 'x', isFalse);
    });
  });

  group('values', () {
    test('rendering nests the time lane Debug shapes', () {
      final validity = _decode(
          _sequence([_utc('240101000000Z'), _generalized('20500101000000Z')]));
      expect(validity.toString(),
          'X509Validity { not_before: X509Time { encoding: UtcTime, year: 2024, month: 1, day: 1, hour: 0, minute: 0, second: 0 }, not_after: X509Time { encoding: GeneralizedTime, year: 2050, month: 1, day: 1, hour: 0, minute: 0, second: 0 } }');
    });

    test('equality follows both endpoints', () {
      final base =
          _decode(_sequence([_utc('240101000000Z'), _utc('241231235959Z')]));
      expect(base,
          _decode(_sequence([_utc('240101000000Z'), _utc('241231235959Z')])));
      expect(
          base.hashCode,
          _decode(_sequence([_utc('240101000000Z'), _utc('241231235959Z')]))
              .hashCode);
      expect(
          base,
          isNot(_decode(
              _sequence([_utc('230101000000Z'), _utc('241231235959Z')]))));
      expect(
          base,
          isNot(_decode(
              _sequence([_utc('240101000000Z'), _utc('251231235959Z')]))));
      expect(base == 'x', isFalse);
    });
  });
}
