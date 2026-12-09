/// Mirror tests for `coding_adventures_x509_name`: every
/// reference test transcribed, plus rendering and equality
/// coverage for each kind, both error wrappers, and all three
/// value types.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_der_tlv/der_tlv.dart' show DerErrorKind;
import 'package:coding_adventures_x509_name/x509_name.dart';
import 'package:test/test.dart';

const _commonName = [0x55, 0x04, 0x03];
const _countryName = [0x55, 0x04, 0x06];

Uint8List _der(int tag, List<int> value) {
  final length = value.length;
  final header = <int>[tag];
  if (length <= 127) {
    header.add(length);
  } else if (length <= 255) {
    header.addAll([0x81, length]);
  } else {
    assert(length <= 65535);
    header.addAll([0x82, length >> 8, length & 0xff]);
  }
  return Uint8List.fromList([...header, ...value]);
}

Uint8List _attribute(List<int> oid, int valueTag, List<int> value) {
  final fields = [..._der(0x06, oid), ..._der(valueTag, value)];
  return _der(0x30, fields);
}

Uint8List _rdn(List<Uint8List> attributes) =>
    _der(0x31, [for (final a in attributes) ...a]);

Uint8List _name(List<Uint8List> rdns) =>
    _der(0x30, [for (final r in rdns) ...r]);

X509Name _decode(Uint8List encoded) {
  final decoder = Asn1Decoder();
  final root = decoder.decodeExact(encoded);
  return decodeX509Name(decoder, root);
}

X509NameError _fails(Uint8List encoded) {
  try {
    _decode(encoded);
  } on X509NameError catch (e) {
    return e;
  }
  fail('expected X509NameError');
}

void main() {
  group('reference mirrors', () {
    test('decodes empty and multivalued names without interpreting values', () {
      final emptyEncoding = _name([]);
      final empty = _decode(emptyEncoding);
      expect(empty.isEmpty, isTrue);
      expect(empty.rdnCount, 0);
      expect(empty.attributeCount, 0);
      expect(empty.encoded, emptyEncoding);
      expect(empty.contents, isEmpty);

      final commonName = _attribute(_commonName, 0x0c, 'A'.codeUnits);
      final country = _attribute(_countryName, 0x13, 'US'.codeUnits);
      expect(
          String.fromCharCodes(commonName)
              .compareTo(String.fromCharCodes(country)),
          lessThan(0));
      final encoded = _name([
        _rdn([commonName, country])
      ]);
      final decoded = _decode(encoded);
      expect(decoded.rdnCount, 1);
      expect(decoded.attributeCount, 2);
      expect(decoded.contents, encoded.sublist(2));

      final firstRdn = decoded.getRdn(0)!;
      expect(firstRdn.length, 2);
      expect(firstRdn.isEmpty, isFalse);
      expect(firstRdn.get(0)!.attributeType.arcs.map((a) => a.toInt()),
          [2, 5, 4, 3]);
      expect(firstRdn.get(0)!.value.value, [0x41]);
      expect(firstRdn.get(0)!.value.tag.number, 12);
      expect(firstRdn.get(0)!.value.tag.constructed, isFalse);
      expect(firstRdn.get(1)!.attributeType.arcs.map((a) => a.toInt()),
          [2, 5, 4, 6]);
      expect(firstRdn.iter().length, 2);
      expect(decoded.rdns().length, 1);
      expect(decoded.getRdn(1), isNull);
    });

    test('keeps rdn sequence boundaries', () {
      final encoded = _name([
        _rdn([_attribute(_countryName, 0x13, 'US'.codeUnits)]),
        _rdn([_attribute(_commonName, 0x0c, 'service.example'.codeUnits)]),
      ]);
      final decoded = _decode(encoded);
      expect(decoded.rdnCount, 2);
      expect(decoded.attributeCount, 2);
      expect(
          decoded.getRdn(0)!.get(0)!.attributeType.arcs.map((a) => a.toInt()),
          [2, 5, 4, 6]);
      expect(
          decoded.getRdn(1)!.get(0)!.attributeType.arcs.map((a) => a.toInt()),
          [2, 5, 4, 3]);
    });

    test('requires name sequence and rdn sets', () {
      final notASequence = Uint8List.fromList([0x31, 0]);
      final error = _fails(notASequence);
      expect(error.kind, const NameStructure(Asn1ErrorKind.unexpectedTag));
      expect(error.offset, 0);

      final attribute = _attribute(_commonName, 0x0c, 'A'.codeUnits);
      final encoded = _name([_der(0x30, attribute.toList())]);
      final setError = _fails(encoded);
      expect(setError.kind, const NameStructure(Asn1ErrorKind.unexpectedTag));
      expect(setError.offset, 2);
    });

    test('rejects empty and unsorted rdns', () {
      final encoded = _name([_rdn([])]);
      final error = _fails(encoded);
      expect(error.kind, const EmptyRelativeDistinguishedName());
      expect(error.offset, 4);

      final commonName = _attribute(_commonName, 0x0c, 'A'.codeUnits);
      final country = _attribute(_countryName, 0x13, 'US'.codeUnits);
      expect(
          String.fromCharCodes(country)
              .compareTo(String.fromCharCodes(commonName)),
          greaterThan(0));
      final unsorted = _name([
        _rdn([country, commonName])
      ]);
      final unsortedError = _fails(unsorted);
      expect(unsortedError.kind, const UnsortedRelativeDistinguishedName());
      expect(unsortedError.offset, greaterThan(4));
    });

    test('attribute requires exact type and value fields', () {
      final missingType = _name([
        _rdn([_der(0x30, [])])
      ]);
      expect(_fails(missingType).kind,
          const InvalidAttribute(AttributeMissingType()));

      final invalidType = _name([
        _rdn([_der(0x30, _der(0x05, []).toList())])
      ]);
      expect(
          _fails(invalidType).kind,
          const InvalidAttribute(
              AttributeInvalidType(Asn1ErrorKind.unexpectedTag)));

      final nonMinimalOidFields = [
        ..._der(0x06, [0x80]),
        ..._der(0x0c, 'A'.codeUnits),
      ];
      final nonMinimalOid = _name([
        _rdn([_der(0x30, nonMinimalOidFields)])
      ]);
      expect(
          _fails(nonMinimalOid).kind,
          const InvalidAttribute(
              AttributeInvalidType(Asn1ErrorKind.nonMinimalObjectIdentifier)));

      final missingValue = _name([
        _rdn([_der(0x30, _der(0x06, _commonName).toList())])
      ]);
      expect(_fails(missingValue).kind,
          const InvalidAttribute(AttributeMissingValue()));

      final fields = [
        ..._der(0x06, _commonName),
        ..._der(0x0c, 'A'.codeUnits),
        ..._der(0x05, []),
      ];
      final trailing = _name([
        _rdn([_der(0x30, fields)])
      ]);
      expect(_fails(trailing).kind,
          const InvalidAttribute(AttributeTrailingElement()));
    });

    test('child framing failures are redacted and located', () {
      final malformedRdn = Uint8List.fromList([0x30, 0x03, 0x31, 0x02, 0x30]);
      final error = _fails(malformedRdn);
      final kind = error.kind;
      expect(kind is NameStructure, isTrue);
      expect((kind as NameStructure).kind, Asn1ErrorKind.framing);
      expect(error.offset, greaterThanOrEqualTo(2));

      final malformedAttribute =
          Uint8List.fromList([0x30, 0x05, 0x31, 0x03, 0x30, 0x02, 0x06]);
      final attributeError = _fails(malformedAttribute);
      final attributeKind = attributeError.kind;
      expect(attributeKind is NameStructure, isTrue);
      expect((attributeKind as NameStructure).kind, Asn1ErrorKind.framing);

      final malformedType = _name([
        _rdn([
          _der(0x30, [0x06, 0x02, 0x55])
        ])
      ]);
      final typeError = _fails(malformedType);
      expect(
          typeError.kind,
          isA<InvalidAttribute>()
              .having((k) => k.kind, 'kind', isA<AttributeStructure>()));
      final typePayload =
          (typeError.kind as InvalidAttribute).kind as AttributeStructure;
      expect(typePayload.kind, Asn1ErrorKind.framing);

      final malformedTrailingFields = [
        ..._der(0x06, _commonName),
        ..._der(0x0c, 'A'.codeUnits),
        0x05,
        0x01,
      ];
      final malformedTrailing = _name([
        _rdn([_der(0x30, malformedTrailingFields)])
      ]);
      final trailingError = _fails(malformedTrailing);
      expect(
          trailingError.kind,
          isA<InvalidAttribute>()
              .having((k) => k.kind, 'kind', isA<AttributeStructure>()));

      final rendered = trailingError.toString();
      expect(rendered, isNot(contains('secret')));
      expect(rendered, contains('byte'));
    });

    test('explicit rdn and total attribute bounds are enforced', () {
      final oneAttributeRdn =
          _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]);
      final encoded = _name(
          [for (var i = 0; i < maxX509NameRdns + 1; i++) oneAttributeRdn]);
      expect(_fails(encoded).kind, const TooManyRelativeDistinguishedNames());

      final attribute = _attribute(_commonName, 0x0c, 'A'.codeUnits);
      final wide = _name([
        _rdn([for (var i = 0; i < maxX509NameAttributes + 1; i++) attribute])
      ]);
      expect(_fails(wide).kind, const TooManyAttributes());
    });

    test('shared depth and element limits are enforced', () {
      final encoded = _name([
        _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)])
      ]);

      X509NameError failsWith(Asn1Limits limits) {
        final decoder = Asn1Decoder(limits);
        final root = decoder.decodeExact(encoded);
        try {
          decodeX509Name(decoder, root);
        } on X509NameError catch (e) {
          return e;
        }
        fail('expected X509NameError');
      }

      final depthError = failsWith(Asn1Limits(maxDepth: 3));
      expect(
          depthError.kind,
          const InvalidAttribute(
              AttributeStructure(Asn1ErrorKind.depthLimitExceeded)));

      for (final entry in [
        (1, const NameStructure(Asn1ErrorKind.elementLimitExceeded)),
        (2, const NameStructure(Asn1ErrorKind.elementLimitExceeded)),
        (
          3,
          const InvalidAttribute(
              AttributeStructure(Asn1ErrorKind.elementLimitExceeded))
        ),
        (
          4,
          const InvalidAttribute(
              AttributeStructure(Asn1ErrorKind.elementLimitExceeded))
        ),
      ]) {
        final error = failsWith(Asn1Limits(maxTotalElements: entry.$1));
        expect(error.kind, entry.$2);
      }
    });

    test('errors never render attribute bytes', () {
      final fields = [
        ..._der(0x06, _commonName),
        ..._der(0x0c, 'secret-name'.codeUnits),
        ..._der(0x05, []),
      ];
      final encoded = _name([
        _rdn([_der(0x30, fields)])
      ]);
      final rendered = _fails(encoded).toString();
      expect(rendered, isNot(contains('secret-name')));
      expect(rendered, isNot(contains('55, 4, 3')));
    });
  });

  group('kinds', () {
    test('renderings carry the reference Display text', () {
      final cases = <X509NameErrorKind, String>{
        const NameStructure(Asn1ErrorKind.unexpectedTag):
            'X.509 Name error Structure(UnexpectedTag) at byte 5',
        NameStructure(Asn1ErrorKind.framing, DerErrorKind.trailingData):
            'X.509 Name error Structure(Framing(TrailingData)) at byte 5',
        const NameStructure(Asn1ErrorKind.framing):
            'X.509 Name error Structure(Framing) at byte 5',
        const TooManyRelativeDistinguishedNames():
            'X.509 Name error TooManyRelativeDistinguishedNames at byte 5',
        const EmptyRelativeDistinguishedName():
            'X.509 Name error EmptyRelativeDistinguishedName at byte 5',
        const TooManyAttributes():
            'X.509 Name error TooManyAttributes at byte 5',
        const UnsortedRelativeDistinguishedName():
            'X.509 Name error UnsortedRelativeDistinguishedName at byte 5',
        const InvalidAttribute(AttributeMissingType()):
            'X.509 Name error InvalidAttribute(MissingType) at byte 5',
        const InvalidAttribute(AttributeMissingValue()):
            'X.509 Name error InvalidAttribute(MissingValue) at byte 5',
        const InvalidAttribute(AttributeTrailingElement()):
            'X.509 Name error InvalidAttribute(TrailingElement) at byte 5',
        const InvalidAttribute(
                AttributeInvalidType(Asn1ErrorKind.unexpectedTag)):
            'X.509 Name error InvalidAttribute(InvalidType(UnexpectedTag)) '
                'at byte 5',
        InvalidAttribute(
            AttributeStructure(Asn1ErrorKind.framing,
                DerErrorKind.truncatedValue)): 'X.509 Name error '
            'InvalidAttribute(Structure(Framing(TruncatedValue))) at byte 5',
      };
      cases.forEach((kind, rendering) {
        expect(X509NameError(kind, 5).toString(), rendering);
      });
    });

    test('equality and hash codes follow the payload', () {
      expect(const NameStructure(Asn1ErrorKind.unexpectedTag),
          const NameStructure(Asn1ErrorKind.unexpectedTag));
      expect(const NameStructure(Asn1ErrorKind.unexpectedTag).hashCode,
          const NameStructure(Asn1ErrorKind.unexpectedTag).hashCode);
      expect(const NameStructure(Asn1ErrorKind.unexpectedTag),
          isNot(const NameStructure(Asn1ErrorKind.nonEmptyNull)));
      expect(
          NameStructure(Asn1ErrorKind.framing, DerErrorKind.trailingData),
          isNot(NameStructure(
              Asn1ErrorKind.framing, DerErrorKind.inputLimitExceeded)));
      expect(const NameStructure(Asn1ErrorKind.unexpectedTag),
          isNot(const TooManyAttributes()));
      expect(const TooManyRelativeDistinguishedNames(),
          const TooManyRelativeDistinguishedNames());
      expect(const TooManyRelativeDistinguishedNames().hashCode,
          const TooManyRelativeDistinguishedNames().hashCode);
      expect(const EmptyRelativeDistinguishedName(),
          const EmptyRelativeDistinguishedName());
      expect(const EmptyRelativeDistinguishedName().hashCode,
          const EmptyRelativeDistinguishedName().hashCode);
      expect(const TooManyAttributes(), const TooManyAttributes());
      expect(const TooManyAttributes().hashCode,
          const TooManyAttributes().hashCode);
      expect(const UnsortedRelativeDistinguishedName(),
          const UnsortedRelativeDistinguishedName());
      expect(const UnsortedRelativeDistinguishedName().hashCode,
          const UnsortedRelativeDistinguishedName().hashCode);
      expect(const InvalidAttribute(AttributeMissingType()),
          const InvalidAttribute(AttributeMissingType()));
      expect(const InvalidAttribute(AttributeMissingType()).hashCode,
          const InvalidAttribute(AttributeMissingType()).hashCode);
      expect(const InvalidAttribute(AttributeMissingType()),
          isNot(const InvalidAttribute(AttributeMissingValue())));
      expect(const InvalidAttribute(AttributeMissingType()),
          isNot(const TooManyAttributes()));
      expect(const TooManyRelativeDistinguishedNames(),
          isNot(const TooManyAttributes()));
      expect(const TooManyAttributes(),
          isNot(const TooManyRelativeDistinguishedNames()));
      expect(const EmptyRelativeDistinguishedName(),
          isNot(const UnsortedRelativeDistinguishedName()));
      expect(const UnsortedRelativeDistinguishedName(),
          isNot(const EmptyRelativeDistinguishedName()));
      expect(const TooManyAttributes(), isNot('x'));
      expect(
          X509NameError(const TooManyAttributes(), 5) ==
              X509NameError(const TooManyAttributes(), 5),
          isTrue);
      expect(X509NameError(const TooManyAttributes(), 5).hashCode,
          X509NameError(const TooManyAttributes(), 5).hashCode);
      expect(
          X509NameError(const TooManyAttributes(), 5) ==
              X509NameError(const TooManyAttributes(), 6),
          isFalse);
      expect(
          X509NameError(const TooManyAttributes(), 5) ==
              X509NameError(const EmptyRelativeDistinguishedName(), 5),
          isFalse);
      expect(X509NameError(const TooManyAttributes(), 5) == 'x', isFalse);
    });

    test('attribute kinds compare by payload', () {
      expect(const AttributeStructure(Asn1ErrorKind.unexpectedTag),
          const AttributeStructure(Asn1ErrorKind.unexpectedTag));
      expect(const AttributeStructure(Asn1ErrorKind.unexpectedTag).hashCode,
          const AttributeStructure(Asn1ErrorKind.unexpectedTag).hashCode);
      expect(const AttributeStructure(Asn1ErrorKind.unexpectedTag),
          isNot(const AttributeMissingType()));
      expect(const AttributeMissingType(), const AttributeMissingType());
      expect(const AttributeMissingType().hashCode,
          const AttributeMissingType().hashCode);
      expect(const AttributeInvalidType(Asn1ErrorKind.unexpectedTag),
          const AttributeInvalidType(Asn1ErrorKind.unexpectedTag));
      expect(const AttributeInvalidType(Asn1ErrorKind.unexpectedTag).hashCode,
          const AttributeInvalidType(Asn1ErrorKind.unexpectedTag).hashCode);
      expect(const AttributeInvalidType(Asn1ErrorKind.unexpectedTag),
          isNot(const AttributeInvalidType(Asn1ErrorKind.nonEmptyNull)));
      expect(
          AttributeInvalidType(
              Asn1ErrorKind.framing, DerErrorKind.trailingData),
          isNot(AttributeInvalidType(
              Asn1ErrorKind.framing, DerErrorKind.truncatedValue)));
      expect(const AttributeMissingValue(), const AttributeMissingValue());
      expect(const AttributeMissingValue().hashCode,
          const AttributeMissingValue().hashCode);
      expect(
          const AttributeTrailingElement(), const AttributeTrailingElement());
      expect(const AttributeTrailingElement().hashCode,
          const AttributeTrailingElement().hashCode);
      expect(const AttributeMissingValue(),
          isNot(const AttributeTrailingElement()));
      expect(const AttributeTrailingElement(),
          isNot(const AttributeMissingValue()));
      expect(const AttributeMissingType(), isNot('x'));
    });
  });

  group('values', () {
    test('names compare by bytes counts and entries', () {
      final encoded = _name([
        _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]),
      ]);
      final base = _decode(encoded);
      expect(base, _decode(encoded));
      expect(base.hashCode, _decode(encoded).hashCode);
      expect(
          base,
          isNot(_decode(_name([
            _rdn([_attribute(_countryName, 0x0c, 'A'.codeUnits)]),
          ]))));
      expect(
          base,
          isNot(_decode(_name([
            _rdn([_attribute(_commonName, 0x0c, 'AA'.codeUnits)]),
          ]))));
      expect(
          base,
          isNot(_decode(_name([
            _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]),
            _rdn([_attribute(_countryName, 0x0c, 'B'.codeUnits)]),
          ]))));
      expect(base == 'x', isFalse);
    });

    test('rdn splits distinguish equal attribute runs', () {
      final oneRdn = _decode(_name([
        _rdn([
          _attribute(_commonName, 0x0c, 'A'.codeUnits),
          _attribute(_countryName, 0x13, 'US'.codeUnits),
        ]),
      ]));
      final twoRdns = _decode(_name([
        _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]),
        _rdn([_attribute(_countryName, 0x13, 'US'.codeUnits)]),
      ]));
      expect(oneRdn, isNot(twoRdns));

      // Same attributes, same split count, different split points.
      final splitAfterOne = _decode(_name([
        _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]),
        _rdn([
          _attribute(_commonName, 0x0c, 'B'.codeUnits),
          _attribute(_countryName, 0x13, 'US'.codeUnits),
        ]),
      ]));
      final splitAfterTwo = _decode(_name([
        _rdn([
          _attribute(_commonName, 0x0c, 'A'.codeUnits),
          _attribute(_commonName, 0x0c, 'B'.codeUnits),
        ]),
        _rdn([_attribute(_countryName, 0x13, 'US'.codeUnits)]),
      ]));
      expect(splitAfterOne, isNot(splitAfterTwo));

      final single = twoRdns.getRdn(0)!;
      expect(
          single,
          _decode(_name([
            _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]),
          ])).getRdn(0));
      expect(
          single.hashCode,
          _decode(_name([
            _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]),
          ])).getRdn(0).hashCode);
      expect(single, isNot(twoRdns.getRdn(1)));
      expect(oneRdn.getRdn(0), isNot(single));
      expect(single == 'x', isFalse);
    });

    test('same bytes at deeper nesting compare unequal', () {
      final inner = _name([
        _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]),
      ]);
      final direct = _decode(inner);
      final outer = _der(0x30, inner.toList());
      final outerDecoder = Asn1Decoder();
      final outerRoot = outerDecoder.decodeExact(outer);
      final nested = decodeX509Name(
          outerDecoder, outerDecoder.sequence(outerRoot).read(outerDecoder)!);
      expect(nested.attributeCount, 1);
      expect(direct, isNot(nested));
    });
  });
}
