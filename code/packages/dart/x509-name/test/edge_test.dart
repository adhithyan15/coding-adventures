/// Edge tests for `coding_adventures_x509_name`: boundary
/// capacities, ordering edges, nested failure offsets,
/// read-stage limits, and accessor domains.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_name/x509_name.dart';
import 'package:test/test.dart';

const _commonName = [0x55, 0x04, 0x03];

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

X509NameError _fails(Uint8List encoded, [Asn1Limits? limits]) {
  final decoder = Asn1Decoder(limits);
  final root = decoder.decodeExact(encoded);
  try {
    decodeX509Name(decoder, root);
  } on X509NameError catch (e) {
    return e;
  }
  fail('expected X509NameError');
}

void main() {
  group('capacities', () {
    test('exactly 32 rdns decode', () {
      final one = _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]);
      final decoder = Asn1Decoder();
      final root = decoder
          .decodeExact(_name([for (var i = 0; i < maxX509NameRdns; i++) one]));
      final name = decodeX509Name(decoder, root);
      expect(name.rdnCount, maxX509NameRdns);
      expect(name.attributeCount, maxX509NameRdns);
    });

    test('the 33rd rdn reports its own offset', () {
      final one = _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]);
      final encoded =
          _name([for (var i = 0; i < maxX509NameRdns + 1; i++) one]);
      final error = _fails(encoded);
      expect(error.kind, const TooManyRelativeDistinguishedNames());
      expect(error.offset, encoded.length - one.length);
    });

    test('exactly 64 attributes decode across two rdns', () {
      final attribute = _attribute(_commonName, 0x0c, 'A'.codeUnits);
      final half = _rdn([for (var i = 0; i < 32; i++) attribute]);
      final decoder = Asn1Decoder();
      final root = decoder.decodeExact(_name([half, half]));
      final name = decodeX509Name(decoder, root);
      expect(name.rdnCount, 2);
      expect(name.attributeCount, maxX509NameAttributes);
    });

    test('the 65th attribute reports its own offset', () {
      final attribute = _attribute(_commonName, 0x0c, 'A'.codeUnits);
      final encoded = _name([
        _rdn([for (var i = 0; i < maxX509NameAttributes + 1; i++) attribute])
      ]);
      final error = _fails(encoded);
      expect(error.kind, const TooManyAttributes());
      // The rejected attribute is the last encoded child.
      expect(error.offset, encoded.length - attribute.length);
    });
  });

  group('ordering', () {
    test('equal neighbours are accepted', () {
      final attribute = _attribute(_commonName, 0x0c, 'A'.codeUnits);
      final decoder = Asn1Decoder();
      final root = decoder.decodeExact(_name([
        _rdn([attribute, attribute])
      ]));
      expect(decodeX509Name(decoder, root).attributeCount, 2);
    });

    test('unsorted members report the later offset', () {
      final small = _attribute(_commonName, 0x0c, 'A'.codeUnits);
      final big = _attribute(_commonName, 0x0c, 'AA'.codeUnits);
      final error = _fails(_name([
        _rdn([big, small])
      ]));
      expect(error.kind, const UnsortedRelativeDistinguishedName());
      expect(error.offset, 2 + 2 + big.length);
    });

    test('ordering resets at each rdn boundary', () {
      final small = _attribute(_commonName, 0x0c, 'A'.codeUnits);
      final big = _attribute(_commonName, 0x0c, 'AA'.codeUnits);
      final decoder = Asn1Decoder();
      final root = decoder.decodeExact(_name([
        _rdn([big]),
        _rdn([small])
      ]));
      expect(decodeX509Name(decoder, root).rdnCount, 2);
    });
  });

  group('nested offsets', () {
    test('truncated members report whole element offsets', () {
      final good = _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]);
      final contents = [...good, 0x30];
      final encoded = _der(0x30, contents);
      final error = _fails(encoded);
      final kind = error.kind;
      expect(kind is NameStructure, isTrue);
      expect((kind as NameStructure).kind, Asn1ErrorKind.framing);
      expect(error.offset, encoded.length);
    });

    test('attribute type failures translate twice', () {
      // A truncated OID inside the type element: attribute-local
      // framing plus both translations.
      final fields = [0x06, 0x02, 0x55];
      final encoded = _name([
        _rdn([_der(0x30, fields)])
      ]);
      final error = _fails(encoded);
      final kind = error.kind;
      expect(kind is InvalidAttribute, isTrue);
      final payload = (kind as InvalidAttribute).kind;
      expect(payload is AttributeStructure, isTrue);
      expect((payload as AttributeStructure).kind, Asn1ErrorKind.framing);
    });

    test('empty rdns report past their header', () {
      final first = _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]);
      final encoded = _name([first, _rdn([])]);
      final error = _fails(encoded);
      expect(error.kind, const EmptyRelativeDistinguishedName());
      expect(error.offset, 2 + first.length + 2);
    });
  });

  group('read-stage limits', () {
    test('element budget exhausts inside members', () {
      final encoded = _name([
        _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]),
      ]);
      // Root plus the RDN read consume 2; the member read trips.
      final error = _fails(encoded, Asn1Limits(maxTotalElements: 2));
      expect(
          error.kind, const NameStructure(Asn1ErrorKind.elementLimitExceeded));
      expect(error.offset, 4);
    });
  });

  group('accessor domains', () {
    test('out-of-domain rdn indices miss without throwing', () {
      final decoder = Asn1Decoder();
      final root = decoder.decodeExact(_name([
        _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]),
      ]));
      final name = decodeX509Name(decoder, root);
      expect(name.getRdn(-1), isNull);
      expect(name.getRdn(1), isNull);
      expect(name.getRdn(32), isNull);
      expect(name.getRdn(0)!.get(-1), isNull);
      expect(name.getRdn(0)!.get(1), isNull);
    });

    test('empty names expose no rdns', () {
      final decoder = Asn1Decoder();
      final root = decoder.decodeExact(_name([]));
      final name = decodeX509Name(decoder, root);
      expect(name.getRdn(0), isNull);
      expect(name.rdns(), isEmpty);
    });
  });

  group('constants', () {
    test('capacities match the reference', () {
      expect(maxX509NameRdns, 32);
      expect(maxX509NameAttributes, 64);
    });
  });
}
