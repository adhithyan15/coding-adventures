/// Edge tests for `coding_adventures_x509_validity`: failure
/// offsets for every shape, truncated trailing reads,
/// before-side translation, mixed-encoding classification, and
/// accessor domains.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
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

X509ValidityError _fails(Uint8List encoded) {
  final decoder = Asn1Decoder();
  final root = decoder.decodeExact(encoded);
  try {
    decodeX509Validity(decoder, root);
  } on X509ValidityError catch (e) {
    return e;
  }
  fail('expected X509ValidityError');
}

void main() {
  group('offsets', () {
    test('empty sequence reports the value offset', () {
      final error = _fails(_sequence([]));
      expect(error.kind, const MissingNotBefore());
      expect(error.offset, 2);
    });

    test('missing after reports the second child offset', () {
      final error = _fails(_sequence([_utc('240101000000Z')]));
      expect(error.kind, const MissingNotAfter());
      expect(error.offset, 17);
    });

    test('trailing elements report the third child offset', () {
      final error = _fails(_sequence([
        _utc('240101000000Z'),
        _utc('250101000000Z'),
        _utc('260101000000Z'),
      ]));
      expect(error.kind, const ValidityTrailingElement());
      expect(error.offset, 32);
    });

    test('truncated trailing reads report framing at the tail', () {
      final encoded = _sequence([
        _utc('240101000000Z'),
        _utc('250101000000Z'),
        Uint8List.fromList([0x17]),
      ]);
      final error = _fails(encoded);
      final kind = error.kind;
      expect(kind is ValidityStructure, isTrue);
      expect((kind as ValidityStructure).kind, Asn1ErrorKind.framing);
      // Same whole-element shape as a truncated field: the
      // framing offset lands at the end of the input.
      expect(error.offset, encoded.length);
    });

    test('before-side failures translate to list offsets', () {
      final error =
          _fails(_sequence([_utc('240001000000Z'), _utc('250101000000Z')]));
      expect(error.kind, const InvalidNotBefore(time.TimeInvalidMonth()));
      expect(error.offset, 6);
    });

    test('pre-2050 generalized endpoints fail the validity choice', () {
      final error = _fails(_sequence([
        _generalized('20491231235959Z'),
        _generalized('20500101000000Z'),
      ]));
      expect(error.kind,
          const InvalidNotBefore(time.TimeGeneralizedTimeBefore2050()));
      // Child offset 2 plus the time-local value offset 2.
      expect(error.offset, 4);
    });

    test('inverted ranges report the after offset', () {
      final error =
          _fails(_sequence([_utc('250101000000Z'), _utc('240101000000Z')]));
      expect(error.kind, const InvertedRange());
      expect(error.offset, 17);
    });
  });

  group('classification', () {
    test('mixed encodings classify by fields', () {
      final decoder = Asn1Decoder();
      final root = decoder.decodeExact(
          _sequence([_utc('491231235959Z'), _generalized('20500101000000Z')]));
      final validity = decodeX509Validity(decoder, root);
      time.X509Time at(Uint8List encoded) {
        final inner = Asn1Decoder();
        return time.decodeX509Time(inner.decodeExact(encoded));
      }

      expect(validity.classify(at(_utc('491231235959Z'))),
          X509ValidityStatus.valid);
      expect(validity.classify(at(_generalized('20500101000000Z'))),
          X509ValidityStatus.valid);
      expect(validity.classify(at(_utc('490101000000Z'))),
          X509ValidityStatus.notYetValid);
      expect(validity.classify(at(_generalized('20510101000000Z'))),
          X509ValidityStatus.expired);
    });

    test('every status value exists exactly once', () {
      expect(X509ValidityStatus.values.length, 3);
      expect(X509ValidityStatus.values[0], X509ValidityStatus.notYetValid);
      expect(X509ValidityStatus.values[1], X509ValidityStatus.valid);
      expect(X509ValidityStatus.values[2], X509ValidityStatus.expired);
    });
  });
}
