/// Edge tests for `coding_adventures_x509_name_comparison`:
/// oid shapes, ordered-match call counts, reflexivity,
/// symmetry, and rotation probing.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_name/x509_name.dart';
import 'package:coding_adventures_x509_name_comparison/x509_name_comparison.dart';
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
  group('oid shapes', () {
    test('different length oids never match', () {
      final left = _decode(_name([
        _rdn([
          _attribute([0x55, 0x04, 0x03], 0x0c, 'A'.codeUnits)
        ])
      ]));
      final right = _decode(_name([
        _rdn([
          _attribute([0x55, 0x04], 0x0c, 'A'.codeUnits)
        ])
      ]));
      var calls = 0;
      expect(
          compareX509NamesBy(left, right, (_, __) {
            calls++;
            return true;
          }),
          isFalse);
      expect(calls, 0);
    });
  });

  group('callback discipline', () {
    test('ordered matches probe once per attribute', () {
      final left = _decode(_name([
        _rdn([
          _attribute(_commonName, 0x0c, 'A'.codeUnits),
          _attribute(_commonName, 0x0c, 'B'.codeUnits),
          _attribute(_commonName, 0x0c, 'C'.codeUnits),
        ]),
      ]));
      final right = _decode(_name([
        _rdn([
          _attribute(_commonName, 0x0c, 'A'.codeUnits),
          _attribute(_commonName, 0x0c, 'B'.codeUnits),
          _attribute(_commonName, 0x0c, 'C'.codeUnits),
        ]),
      ]));
      var calls = 0;
      expect(
          compareX509NamesBy(left, right, (l, r) {
            calls++;
            return _exactValue(l, r);
          }),
          isTrue);
      expect(calls, 3);
    });

    test('rotations re-probe skipped candidates', () {
      // DER sorting normalizes identical multisets, so rotation
      // needs tag-mixed values under a tag-blind callback: right
      // sorts to [B-utf8, C-utf8, A-print], so left A probes all
      // three (3 calls) before B and C match in order (1 each).
      final left = _decode(_name([
        _rdn([
          _attribute(_commonName, 0x0c, 'A'.codeUnits),
          _attribute(_commonName, 0x0c, 'B'.codeUnits),
          _attribute(_commonName, 0x0c, 'C'.codeUnits),
        ]),
      ]));
      final right = _decode(_name([
        _rdn([
          _attribute(_commonName, 0x13, 'A'.codeUnits),
          _attribute(_commonName, 0x0c, 'B'.codeUnits),
          _attribute(_commonName, 0x0c, 'C'.codeUnits),
        ]),
      ]));
      var calls = 0;
      expect(
          compareX509NamesBy(left, right, (l, r) {
            calls++;
            return _textBytes(l, r);
          }),
          isTrue);
      expect(calls, 5);
    });
  });

  group('laws', () {
    test('comparison is reflexive', () {
      final name = _decode(_name([
        _rdn([
          _attribute(_commonName, 0x0c, 'A'.codeUnits),
          _attribute(_commonName, 0x13, 'US'.codeUnits),
        ]),
        _rdn([_attribute(_commonName, 0x0c, 'B'.codeUnits)]),
      ]));
      expect(compareX509NamesBy(name, name, _exactValue), isTrue);
    });

    test('comparison is symmetric', () {
      final left = _decode(_name([
        _rdn([
          _attribute(_commonName, 0x0c, 'A'.codeUnits),
          _attribute(_commonName, 0x0c, 'B'.codeUnits),
        ]),
      ]));
      final right = _decode(_name([
        _rdn([
          _attribute(_commonName, 0x0c, 'B'.codeUnits),
          _attribute(_commonName, 0x0c, 'A'.codeUnits),
        ]),
      ]));
      expect(compareX509NamesBy(left, right, _exactValue),
          compareX509NamesBy(right, left, _exactValue));
    });
  });
}
