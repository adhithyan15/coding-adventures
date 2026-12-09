/// Edge tests for `coding_adventures_x509_subject_alt_name`:
/// rfc822Name coverage, registeredID retention rules, opaque
/// counting, relative DNS order, constructed mismatches, and
/// address domains.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_subject_alt_name/x509_subject_alt_name.dart';
import 'package:test/test.dart';

const _subjectAltNameOidDer = [0x55, 0x1d, 0x11];

Uint8List _element(int tag, List<int> value) =>
    Uint8List.fromList([tag, value.length, ...value]);

Uint8List _sequence(List<Uint8List> fields) =>
    _element(0x30, [for (final f in fields) ...f]);

Uint8List _extension(List<int> payload) => _element(0x30, [
      ..._element(0x06, _subjectAltNameOidDer),
      ..._element(0x04, payload),
    ]);

SubjectAlternativeName _decode(Uint8List encoded) {
  final decoder = Asn1Decoder();
  final root = decoder.decodeExact(encoded);
  final generic = decodeX509Extension(decoder, root);
  return decodeSubjectAltName(decoder, generic);
}

SubjectAltNameError _fails(Uint8List encoded) {
  try {
    _decode(encoded);
  } on SubjectAltNameError catch (e) {
    return e;
  }
  fail('expected SubjectAltNameError');
}

void main() {
  group('rfc822 names', () {
    test('tag 1 validates as opaque ia5', () {
      final valid = _decode(_extension(_sequence([
        _element(0x81, 'user@example.test'.codeUnits),
      ]).toList()));
      expect(valid.length, 1);
      expect(valid.dnsNames, isEmpty);
      expect(valid.opaqueNames, 1);

      final error = _fails(_extension(_sequence([
        _element(0x81, [0x61, 0x80]),
      ]).toList()));
      expect(error.kind, const InvalidIa5Name(Asn1ErrorKind.nonAsciiIa5String));
      expect(error.offset, 5);
    });
  });

  group('registered ids', () {
    test('valid ids are opaque but counted', () {
      final decoded = _decode(_extension(_sequence([
        _element(0x88, [0x2a, 0x03, 0x04]),
      ]).toList()));
      expect(decoded.length, 1);
      expect(decoded.opaqueNames, 1);
      expect(decoded.dnsNames, isEmpty);
      expect(decoded.ipAddresses, isEmpty);
    });
  });

  group('ordering', () {
    test('dns names keep relative wire order across choices', () {
      final decoded = _decode(_extension(_sequence([
        _element(0x82, 'b.example'.codeUnits),
        _element(0x87, [10, 0, 0, 1]),
        _element(0x82, 'a.example'.codeUnits),
      ]).toList()));
      expect(decoded.dnsNames, ['b.example', 'a.example']);
      expect(decoded.ipAddresses.length, 1);
      expect(decoded.length, 3);
    });
  });

  group('tags', () {
    test('constructed registered ids mismatch the primitive form', () {
      final error = _fails(_extension(_sequence([
        _element(0xa8, [0x2a, 0x03]),
      ]).toList()));
      expect(error.kind, const InvalidGeneralNameTag());
      expect(error.offset, 2);
    });

    test('high context numbers are unknown choices', () {
      // Single-byte tags only; multi-byte tag markers are a
      // framing concern the cursor layer owns.
      for (final tag in [0x89, 0x8a, 0x8f, 0xa9, 0xaf]) {
        final error = _fails(_extension(_sequence([
          _element(tag, [0x41]),
        ]).toList()));
        expect(error.kind, const InvalidGeneralNameTag());
        expect(error.offset, 2);
      }
    });
  });

  group('extension identity', () {
    test('wrong arc counts fail before payload access', () {
      for (final oid in [
        [0x55, 0x1d],
        [0x55, 0x1d, 0x11, 0x05],
      ]) {
        final fields = <int>[
          ..._element(0x06, oid),
          ..._element(0x04, [0x30, 0x00]),
        ];
        final error = _fails(_element(0x30, fields));
        expect(error.kind, const WrongExtensionId());
        expect(error.offset, 0);
      }
    });
  });

  group('addresses', () {
    test('same length addresses compare by octets', () {
      final left = _decode(_extension(_sequence([
        _element(0x87, [192, 0, 2, 44]),
      ]).toList()));
      final right = _decode(_extension(_sequence([
        _element(0x87, [192, 0, 2, 45]),
      ]).toList()));
      expect(left.ipAddresses[0], isNot(right.ipAddresses[0]));
      expect(
          left.ipAddresses[0].hashCode, isNot(right.ipAddresses[0].hashCode));
    });

    test('all zero addresses are valid identities', () {
      final decoded = _decode(_extension(_sequence([
        _element(0x87, [0, 0, 0, 0]),
        _element(0x87, List.filled(16, 0)),
      ]).toList()));
      expect(decoded.ipAddresses.length, 2);
      expect(decoded.ipAddresses[0].isV4, isTrue);
      expect(decoded.ipAddresses[1].isV6, isTrue);
    });
  });
}
