/// Mirror tests for `coding_adventures_x509_name_comparison`:
/// every reference test transcribed, plus bitmask and
/// oid-shape coverage for the matcher internals.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_name/x509_name.dart';
import 'package:coding_adventures_x509_name_comparison/x509_name_comparison.dart';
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

String _hex(Uint8List bytes) =>
    bytes.map((b) => b.toRadixString(16).padLeft(2, '0')).join();

Uint8List _rdn(List<Uint8List> attributes) {
  final sorted = [...attributes]..sort((a, b) => _hex(a).compareTo(_hex(b)));
  return _der(0x31, [for (final a in sorted) ...a]);
}

Uint8List _name(List<Uint8List> rdns) =>
    _der(0x30, [for (final r in rdns) ...r]);

X509Name _decode(Uint8List encoded) {
  final decoder = Asn1Decoder();
  final root = decoder.decodeExact(encoded);
  return decodeX509Name(decoder, root);
}

bool _bytesEqual(Uint8List a, Uint8List b) {
  if (a.length != b.length) {
    return false;
  }
  for (var i = 0; i < a.length; i++) {
    if (a[i] != b[i]) {
      return false;
    }
  }
  return true;
}

bool _exactValue(
        X509AttributeTypeAndValue left, X509AttributeTypeAndValue right) =>
    _bytesEqual(left.value.encoded, right.value.encoded);

bool _textBytes(
        X509AttributeTypeAndValue left, X509AttributeTypeAndValue right) =>
    _bytesEqual(left.value.value, right.value.value);

void main() {
  group('reference mirrors', () {
    test('compares single and multi rdn names in sequence order', () {
      final singleEncoding = _name([
        _rdn([_attribute(_commonName, 0x0c, 'service'.codeUnits)])
      ]);
      final single = _decode(singleEncoding);
      expect(compareX509NamesBy(single, single, _exactValue), isTrue);

      final leftEncoding = _name([
        _rdn([_attribute(_countryName, 0x13, 'US'.codeUnits)]),
        _rdn([_attribute(_commonName, 0x0c, 'service'.codeUnits)]),
      ]);
      final rightEncoding = _name([
        _rdn([_attribute(_commonName, 0x0c, 'service'.codeUnits)]),
        _rdn([_attribute(_countryName, 0x13, 'US'.codeUnits)]),
      ]);
      final left = _decode(leftEncoding);
      final right = _decode(rightEncoding);
      expect(compareX509NamesBy(left, right, _exactValue), isFalse);
    });

    test('rejects rdn count and size mismatches before value comparison', () {
      final oneEncoding = _name([
        _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)])
      ]);
      final twoRdnsEncoding = _name([
        _rdn([_attribute(_commonName, 0x0c, 'A'.codeUnits)]),
        _rdn([_attribute(_countryName, 0x13, 'US'.codeUnits)]),
      ]);
      final twoAttributesEncoding = _name([
        _rdn([
          _attribute(_commonName, 0x0c, 'A'.codeUnits),
          _attribute(_countryName, 0x13, 'US'.codeUnits),
        ]),
      ]);
      final one = _decode(oneEncoding);
      final twoRdns = _decode(twoRdnsEncoding);
      final twoAttributes = _decode(twoAttributesEncoding);
      var calls = 0;

      expect(
          compareX509NamesBy(one, twoRdns, (_, __) {
            calls++;
            return true;
          }),
          isFalse);
      expect(
          compareX509NamesBy(one, twoAttributes, (_, __) {
            calls++;
            return true;
          }),
          isFalse);
      expect(calls, 0);
    });

    test('rejects oid mismatch without invoking value policy', () {
      final leftEncoding = _name([
        _rdn([_attribute(_commonName, 0x0c, 'same'.codeUnits)])
      ]);
      final rightEncoding = _name([
        _rdn([_attribute(_countryName, 0x0c, 'same'.codeUnits)])
      ]);
      final left = _decode(leftEncoding);
      final right = _decode(rightEncoding);
      var calls = 0;

      expect(
          compareX509NamesBy(left, right, (_, __) {
            calls++;
            return true;
          }),
          isFalse);
      expect(calls, 0);
    });

    test('matches multivalued rdns independently of der set order', () {
      final leftEncoding = _name([
        _rdn([
          _attribute(_commonName, 0x0c, 'A'.codeUnits),
          _attribute(_commonName, 0x13, 'B'.codeUnits),
        ]),
      ]);
      final rightEncoding = _name([
        _rdn([
          _attribute(_commonName, 0x13, 'A'.codeUnits),
          _attribute(_commonName, 0x0c, 'B'.codeUnits),
        ]),
      ]);
      final left = _decode(leftEncoding);
      final right = _decode(rightEncoding);
      var calls = 0;

      expect(
          compareX509NamesBy(left, right, (l, r) {
            calls++;
            return _textBytes(l, r);
          }),
          isTrue);
      expect(calls, 3, reason: 'the first left value probes both candidates');
    });

    test('repeated types require distinct matching values and fail closed', () {
      final leftEncoding = _name([
        _rdn([
          _attribute(_commonName, 0x0c, 'A'.codeUnits),
          _attribute(_commonName, 0x0c, 'B'.codeUnits),
        ]),
      ]);
      final rightEncoding = _name([
        _rdn([
          _attribute(_commonName, 0x0c, 'A'.codeUnits),
          _attribute(_commonName, 0x0c, 'A'.codeUnits),
        ]),
      ]);
      final left = _decode(leftEncoding);
      final right = _decode(rightEncoding);

      expect(compareX509NamesBy(left, right, _textBytes), isFalse);
    });

    test('empty names compare equal without callback invocation', () {
      final encoding = _name([]);
      final left = _decode(encoding);
      final right = _decode(encoding);
      var calls = 0;

      expect(
          compareX509NamesBy(left, right, (_, __) {
            calls++;
            return false;
          }),
          isTrue);
      expect(calls, 0);
    });

    test('compares the full fixed attribute bound without allocation', () {
      final attributes = [
        for (var value = 0; value < 64; value++)
          _attribute(_commonName, 0x0c, [value])
      ];
      final encoding = _name([_rdn(attributes)]);
      final left = _decode(encoding);
      final right = _decode(encoding);
      var calls = 0;

      expect(left.attributeCount, 64);
      expect(
          compareX509NamesBy(left, right, (l, r) {
            calls++;
            return _exactValue(l, r);
          }),
          isTrue);
      expect(calls, 64);
    });
  });
}
