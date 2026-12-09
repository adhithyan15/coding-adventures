/// Mirror tests for `coding_adventures_x509_subject_alt_name`:
/// every reference test transcribed (the identity-matcher
/// integration is covered on the SAN side only: no Dart
/// `tls-server-identity` lane exists yet), plus rendering and
/// equality coverage for each kind, the error wrapper, and the
/// address type.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;
import 'package:coding_adventures_x509_extension/x509_extension.dart';
import 'package:coding_adventures_x509_subject_alt_name/x509_subject_alt_name.dart';
import 'package:test/test.dart';

const _subjectAltNameOidDer = [0x55, 0x1d, 0x11];
const _keyUsageOidDer = [0x55, 0x1d, 0x0f];

Uint8List _derLength(int length) {
  if (length < 128) {
    return Uint8List.fromList([length]);
  }
  final bytes =
      length.toRadixString(16).padLeft((length.bitLength + 7) ~/ 8 * 2, '0');
  final significant = [
    for (var i = 0; i < bytes.length; i += 2)
      int.parse(bytes.substring(i, i + 2), radix: 16)
  ];
  return Uint8List.fromList([0x80 | significant.length, ...significant]);
}

Uint8List _element(int tag, List<int> value) =>
    Uint8List.fromList([tag, ..._derLength(value.length), ...value]);

Uint8List _sequence(List<Uint8List> fields) =>
    _element(0x30, [for (final f in fields) ...f]);

Uint8List _extension(List<int> oidContents, bool critical, List<int> payload) =>
    _element(0x30, [
      ..._element(0x06, oidContents),
      if (critical) ...[0x01, 0x01, 0xff],
      ..._element(0x04, payload),
    ]);

SubjectAlternativeName _decode(Uint8List encoded, [Asn1Limits? limits]) {
  final decoder = Asn1Decoder(limits);
  final root = decoder.decodeExact(encoded);
  final generic = decodeX509Extension(decoder, root);
  return decodeSubjectAltName(decoder, generic);
}

SubjectAltNameError _fails(Uint8List encoded, [Asn1Limits? limits]) {
  try {
    _decode(encoded, limits);
  } on SubjectAltNameError catch (e) {
    return e;
  }
  fail('expected SubjectAltNameError');
}

void main() {
  group('reference mirrors', () {
    test('retains dns and typed ip identities and counts other choices', () {
      expect(subjectAltNameOid, [2, 5, 29, 17]);
      final ipv6 = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];
      final payload = _sequence([
        _element(0x81, 'ops@example.test'.codeUnits),
        _element(0x82, 'api.example.test'.codeUnits),
        _element(0x86, 'https://example.test/status'.codeUnits),
        _element(0x87, [192, 0, 2, 44]),
        _element(0x87, ipv6),
        _element(0x88, [0x2a, 0x03, 0x04]),
        _element(0xa0, [0x05, 0x00]),
        _element(0xa3, [0x30, 0x00]),
        _element(0xa4, [0x30, 0x00]),
        _element(0xa5, [0x30, 0x00]),
      ]);
      final encoded =
          _extension(_subjectAltNameOidDer, false, payload.toList());
      final decoded = _decode(encoded);

      expect(decoded.length, 10);
      expect(decoded.isEmpty, isFalse);
      expect(decoded.dnsNames, ['api.example.test']);
      expect(decoded.ipAddresses.length, 2);
      expect(decoded.ipAddresses[0].octets, [192, 0, 2, 44]);
      expect(decoded.ipAddresses[0].isV4, isTrue);
      expect(decoded.ipAddresses[0].isV6, isFalse);
      expect(decoded.ipAddresses[1].octets, ipv6);
      expect(decoded.ipAddresses[1].isV4, isFalse);
      expect(decoded.ipAddresses[1].isV6, isTrue);
      expect(decoded.opaqueNames, 7);
      expect(decoded.toString(),
          'SubjectAlternativeName { dns_names: 1, ip_addresses: 2, opaque_names: 7 }');
    });

    test('criticality remains caller owned', () {
      final payload = _sequence([_element(0x82, 'critical.example'.codeUnits)]);
      final encoded = _extension(_subjectAltNameOidDer, true, payload.toList());
      final decoded = _decode(encoded);
      expect(decoded.dnsNames, ['critical.example']);
    });

    test('decoded slices expose matcher inputs without conversion', () {
      // The reference drives `tls-server-identity` here; no Dart
      // lane exists yet, so this mirror pins the SAN-side shapes
      // the matcher consumes: DNS strings and 4/16-octet IPs.
      final payload = _sequence([
        _element(0x82, 'api.example.test'.codeUnits),
        _element(0x87, [192, 0, 2, 44]),
      ]);
      final encoded =
          _extension(_subjectAltNameOidDer, false, payload.toList());
      final decoded = _decode(encoded);
      expect(decoded.dnsNames, ['api.example.test']);
      expect(decoded.ipAddresses.length, 1);
      expect(decoded.ipAddresses[0].octets, [192, 0, 2, 44]);
    });

    test('rejects wrong extension before payload access', () {
      final encoded = _extension(_keyUsageOidDer, false, [0xde, 0xad]);
      final error = _fails(encoded);
      expect(error.kind, const WrongExtensionId());
      expect(error.offset, 0);
    });

    test('requires one non empty exact sequence', () {
      final empty = _sequence([]);
      final error =
          _fails(_extension(_subjectAltNameOidDer, false, empty.toList()));
      expect(error.kind, const SanEmpty());
      expect(error.offset, 2);

      for (final payload in [
        <int>[],
        [0x31, 0],
        [0x30, 0, 0x05, 0],
      ]) {
        expect(_fails(_extension(_subjectAltNameOidDer, false, payload)).kind,
            isA<SanStructure>());
      }
    });

    test('enforces fixed general name capacity', () {
      final names = [
        for (var i = 0; i < maxGeneralNames; i++) _element(0x82, 'a'.codeUnits)
      ];
      final payload = _sequence(names);
      final encoded =
          _extension(_subjectAltNameOidDer, false, payload.toList());
      final decoded = _decode(encoded);
      expect(decoded.length, maxGeneralNames);
      expect(decoded.dnsNames.length, maxGeneralNames);

      final tooMany = [...names, _element(0x82, 'b'.codeUnits)];
      final overPayload = _sequence(tooMany);
      final lastOffset = overPayload.length - tooMany.last.length;
      final error = _fails(
          _extension(_subjectAltNameOidDer, false, overPayload.toList()));
      expect(error.kind, const TooManyNames());
      expect(error.offset, lastOffset);
    });

    test('requires exact context specific tag forms', () {
      for (final invalid in [
        _element(0x16, 'universal'.codeUnits),
        _element(0x42, 'application'.codeUnits),
        _element(0xc2, 'private'.codeUnits),
        _element(0xa2, 'constructed-dns'.codeUnits),
        _element(0x80, 'primitive-other'.codeUnits),
        _element(0x89, 'unknown'.codeUnits),
      ]) {
        final payload = _sequence([invalid]);
        final error =
            _fails(_extension(_subjectAltNameOidDer, false, payload.toList()));
        expect(error.kind, const InvalidGeneralNameTag());
        expect(error.offset, 2);
      }
    });

    test('rejects empty general names of every supported shape', () {
      for (final tag in [
        0xa0,
        0x81,
        0x82,
        0xa3,
        0xa4,
        0xa5,
        0x86,
        0x87,
        0x88
      ]) {
        final payload = _sequence([_element(tag, [])]);
        final error =
            _fails(_extension(_subjectAltNameOidDer, false, payload.toList()));
        expect(error.kind, const EmptyGeneralName());
        expect(error.offset, 4);
      }
    });

    test('validates all ia5 choices', () {
      for (final tag in [0x81, 0x82, 0x86]) {
        final payload = _sequence([
          _element(tag, [0x61, 0x80])
        ]);
        final error =
            _fails(_extension(_subjectAltNameOidDer, false, payload.toList()));
        expect(
            error.kind, const InvalidIa5Name(Asn1ErrorKind.nonAsciiIa5String));
        expect(error.offset, 5);
      }
    });

    test('rejects non address ip lengths', () {
      for (final length in [1, 3, 5, 15, 17]) {
        final payload = _sequence([_element(0x87, List.filled(length, 0))]);
        final error =
            _fails(_extension(_subjectAltNameOidDer, false, payload.toList()));
        expect(error.kind, const InvalidIpAddressLength());
        expect(error.offset, 4);
      }
    });

    test('validates registered ids', () {
      for (final entry in [
        ([0x80], Asn1ErrorKind.nonMinimalObjectIdentifier, 4),
        ([0x2a, 0x86], Asn1ErrorKind.unterminatedObjectIdentifier, 6),
      ]) {
        final payload = _sequence([_element(0x88, entry.$1)]);
        final error =
            _fails(_extension(_subjectAltNameOidDer, false, payload.toList()));
        expect(error.kind, InvalidRegisteredId(entry.$2));
        expect(error.offset, entry.$3);
      }
    });

    test('malformed child reports payload local offset', () {
      final contents = [
        ..._element(0x82, 'ok.example'.codeUnits),
        0x82,
        0x02,
        0x78,
      ];
      final payload = _element(0x30, contents);
      final error =
          _fails(_extension(_subjectAltNameOidDer, false, payload.toList()));
      final kind = error.kind;
      expect(kind is SanStructure, isTrue);
      expect((kind as SanStructure).kind, Asn1ErrorKind.framing);
      expect(error.offset, payload.length);
    });

    test('shared depth element and oid limits are enforced', () {
      final payload = _sequence([
        _element(0x88, [0x2a, 0x03, 0x04, 0x05])
      ]);
      final encoded =
          _extension(_subjectAltNameOidDer, false, payload.toList());

      final outerDecoder = Asn1Decoder();
      final outer = outerDecoder.decodeExact(encoded);
      final generic = decodeX509Extension(outerDecoder, outer);
      final depthDecoder = Asn1Decoder(Asn1Limits(maxDepth: 1));
      try {
        decodeSubjectAltName(depthDecoder, generic);
        fail('expected SubjectAltNameError');
      } on SubjectAltNameError catch (e) {
        expect(e.kind, const SanStructure(Asn1ErrorKind.depthLimitExceeded));
      }

      final elementError = _fails(encoded, Asn1Limits(maxTotalElements: 4));
      expect(elementError.kind,
          const SanStructure(Asn1ErrorKind.elementLimitExceeded));

      final oidError = _fails(encoded, Asn1Limits(maxOidArcs: 4));
      expect(oidError.kind,
          const InvalidRegisteredId(Asn1ErrorKind.oidArcLimitExceeded));
    });

    test('diagnostics are redacted', () {
      const secret = 'secret.internal.example';
      final payload = _sequence([
        _element(0x82, [...secret.codeUnits, 0x80])
      ]);
      final error =
          _fails(_extension(_subjectAltNameOidDer, false, payload.toList()));
      final diagnostic = '${error.toString()} ${error.toString()}';
      expect(diagnostic, isNot(contains(secret)));
    });
  });

  group('kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <SubjectAltNameErrorKind, String>{
        const WrongExtensionId():
            'X.509 subject alternative name error WrongExtensionId at byte 6',
        const SanStructure(Asn1ErrorKind.unexpectedTag):
            'X.509 subject alternative name error Structure(UnexpectedTag) '
                'at byte 6',
        SanStructure(Asn1ErrorKind.framing, DerErrorKind.trailingData):
            'X.509 subject alternative name error '
                'Structure(Framing(TrailingData)) at byte 6',
        const SanStructure(Asn1ErrorKind.framing):
            'X.509 subject alternative name error Structure(Framing) at byte 6',
        const SanEmpty():
            'X.509 subject alternative name error Empty at byte 6',
        const TooManyNames():
            'X.509 subject alternative name error TooManyNames at byte 6',
        const InvalidGeneralNameTag():
            'X.509 subject alternative name error InvalidGeneralNameTag '
                'at byte 6',
        const EmptyGeneralName():
            'X.509 subject alternative name error EmptyGeneralName at byte 6',
        const InvalidIa5Name(Asn1ErrorKind.nonAsciiIa5String):
            'X.509 subject alternative name error '
                'InvalidIa5Name(NonAsciiIa5String) at byte 6',
        const InvalidIpAddressLength():
            'X.509 subject alternative name error InvalidIpAddressLength '
                'at byte 6',
        const InvalidRegisteredId(Asn1ErrorKind.oidArcLimitExceeded):
            'X.509 subject alternative name error '
                'InvalidRegisteredId(OidArcLimitExceeded) at byte 6',
      };
      cases.forEach((kind, rendering) {
        expect(SubjectAltNameError(kind, 6).toString(), rendering);
      });
    });

    test('equality and hash codes follow the payload', () {
      const all = [
        WrongExtensionId(),
        SanStructure(Asn1ErrorKind.unexpectedTag),
        SanEmpty(),
        TooManyNames(),
        InvalidGeneralNameTag(),
        EmptyGeneralName(),
        InvalidIa5Name(Asn1ErrorKind.nonAsciiIa5String),
        InvalidIpAddressLength(),
        InvalidRegisteredId(Asn1ErrorKind.oidArcLimitExceeded),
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
      expect({for (final kind in all) kind.hashCode}.length, 9);
      expect(
          SanStructure(Asn1ErrorKind.framing, DerErrorKind.trailingData),
          isNot(SanStructure(
              Asn1ErrorKind.framing, DerErrorKind.inputLimitExceeded)));
      expect(const SanStructure(Asn1ErrorKind.unexpectedTag),
          isNot(const SanStructure(Asn1ErrorKind.elementLimitExceeded)));
      expect(InvalidIa5Name(Asn1ErrorKind.nonAsciiIa5String),
          isNot(InvalidIa5Name(Asn1ErrorKind.unexpectedTag)));
      expect(InvalidRegisteredId(Asn1ErrorKind.oidArcLimitExceeded),
          isNot(InvalidRegisteredId(Asn1ErrorKind.unexpectedTag)));
      expect(
          SubjectAltNameError(const WrongExtensionId(), 0) ==
              SubjectAltNameError(const WrongExtensionId(), 0),
          isTrue);
      expect(SubjectAltNameError(const WrongExtensionId(), 0).hashCode,
          SubjectAltNameError(const WrongExtensionId(), 0).hashCode);
      expect(
          SubjectAltNameError(const WrongExtensionId(), 0) ==
              SubjectAltNameError(const WrongExtensionId(), 1),
          isFalse);
      expect(
          SubjectAltNameError(const WrongExtensionId(), 0) ==
              SubjectAltNameError(const SanEmpty(), 0),
          isFalse);
      expect(SubjectAltNameError(const WrongExtensionId(), 0) == 'x', isFalse);
    });
  });

  group('values', () {
    test('addresses compare by octets', () {
      final payload = _sequence([
        _element(0x87, [192, 0, 2, 44]),
        _element(0x87, [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]),
      ]);
      final decoded =
          _decode(_extension(_subjectAltNameOidDer, false, payload.toList()));
      final v4 = decoded.ipAddresses[0];
      final v6 = decoded.ipAddresses[1];
      expect(v4, decoded.ipAddresses[0]);
      expect(v4.hashCode, decoded.ipAddresses[0].hashCode);
      expect(v4, isNot(v6));
      expect(v4 == 'x', isFalse);
      // Copies, not views: mutating a returned array is isolated.
      v4.octets[0] = 0;
      expect(decoded.ipAddresses[0].octets[0], 192);
    });

    test('constants carry the oid and capacity', () {
      expect(subjectAltNameOid, [2, 5, 29, 17]);
      expect(maxGeneralNames, 256);
    });
  });
}
