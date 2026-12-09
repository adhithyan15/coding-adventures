/// Edge tests for `coding_adventures_x509_name_value_policy`:
/// copy isolation, arc validation boundaries, preflight
/// ordering, and mismatch shapes.
library;

import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_name/x509_name.dart';
import 'package:coding_adventures_x509_name_value_policy/x509_name_value_policy.dart';
import 'package:test/test.dart';

List<BigInt> _arcs(List<int> arcs) =>
    [for (final arc in arcs) BigInt.from(arc)];

Uint8List _der(int tag, List<int> value) {
  final length = value.length;
  final header = <int>[tag];
  if (length <= 127) {
    header.add(length);
  } else if (length <= 255) {
    header.addAll([0x81, length]);
  } else {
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

void main() {
  group('copy isolation', () {
    test('entries copy caller arcs both directions', () {
      final source = _arcs([2, 5, 4, 3]);
      final entry = X509NameValuePolicyEntry(
          source, X509NameValueComparisonRule.exactDer);
      source[3] = BigInt.from(99);
      expect(entry.attributeType.map((a) => a.toInt()), [2, 5, 4, 3]);
      expect(
          () => entry.attributeType[0] = BigInt.zero, throwsUnsupportedError);
    });

    test('policies copy caller entry lists both directions', () {
      final source = [
        X509NameValuePolicyEntry(
            _arcs([2, 5, 4, 3]), X509NameValueComparisonRule.exactDer),
      ];
      final policy = X509NameValuePolicy(source);
      source.clear();
      expect(policy.entries.length, 1);
      expect(() => policy.entries.clear(), throwsUnsupportedError);
    });
  });

  group('arc validation', () {
    test('second-arc-first oids are valid', () {
      final policy = X509NameValuePolicy([
        X509NameValuePolicyEntry(
            _arcs([2, 999]), X509NameValueComparisonRule.exactDer),
        X509NameValuePolicyEntry(
            _arcs([0, 9, 1]), X509NameValueComparisonRule.exactDer),
        X509NameValuePolicyEntry(
            _arcs([1, 2, 3]), X509NameValueComparisonRule.exactDer),
      ]);
      expect(policy.entries.length, 3);
    });

    test('negative arcs are rejected', () {
      for (final arcs in [
        [-1, 5],
        [2, 5, -1],
      ]) {
        try {
          X509NameValuePolicy([
            X509NameValuePolicyEntry(
                _arcs(arcs), X509NameValueComparisonRule.exactDer),
          ]);
          fail('expected X509NameValuePolicyDefinitionError');
        } on X509NameValuePolicyDefinitionError catch (e) {
          expect(e.kind, const InvalidAttributeType());
        }
      }
    });

    test('prefix-related arcs are distinct types', () {
      final policy = X509NameValuePolicy([
        X509NameValuePolicyEntry(
            _arcs([2, 5, 4, 3]), X509NameValueComparisonRule.exactDer),
        X509NameValuePolicyEntry(
            _arcs([2, 5, 4]), X509NameValueComparisonRule.exactDer),
      ]);
      expect(policy.entries.length, 2);
    });

    test('exactly 64 entries are accepted', () {
      final policy = X509NameValuePolicy([
        for (var suffix = 0; suffix < maxX509NameValuePolicyEntries; suffix++)
          X509NameValuePolicyEntry(
              _arcs([2, 999, suffix]), X509NameValueComparisonRule.exactDer),
      ]);
      expect(policy.entries.length, maxX509NameValuePolicyEntries);
    });
  });

  group('preflight ordering', () {
    test('left failures win over right failures', () {
      final policy = X509NameValuePolicy([
        X509NameValuePolicyEntry(_arcs([2, 5, 4, 3]),
            X509NameValueComparisonRule.directoryStringScalar),
      ]);
      final left = _decode(_name([
        _rdn([
          _attribute([0x55, 0x04, 0x06], 0x13, 'US'.codeUnits)
        ]),
      ]));
      final right = _decode(_name([
        _rdn([
          _attribute([0x55, 0x04, 0x03], 0x16, 'A'.codeUnits)
        ]),
      ]));
      try {
        policy.compareNames(left, right);
        fail('expected X509NameValueComparisonError');
      } on X509NameValueComparisonError catch (e) {
        // Left is unconfigured; right is malformed. Preflight
        // runs left first, so the left failure wins.
        expect(e.kind, const UnconfiguredAttributeType());
      }
    });

    test('empty policies reject non-empty names', () {
      final policy = X509NameValuePolicy([]);
      final name = _decode(_name([
        _rdn([
          _attribute([0x55, 0x04, 0x03], 0x0c, 'A'.codeUnits)
        ]),
      ]));
      try {
        policy.compareNames(name, name);
        fail('expected X509NameValueComparisonError');
      } on X509NameValueComparisonError catch (e) {
        expect(e.kind, const UnconfiguredAttributeType());
      }
    });
  });

  group('mismatches', () {
    test('different length exact values mismatch', () {
      final policy = X509NameValuePolicy([
        X509NameValuePolicyEntry(
            _arcs([2, 5, 4, 5]), X509NameValueComparisonRule.exactDer),
      ]);
      final left = _decode(_name([
        _rdn([
          _attribute([0x55, 0x04, 0x05], 0x13, 'A'.codeUnits)
        ]),
      ]));
      final right = _decode(_name([
        _rdn([
          _attribute([0x55, 0x04, 0x05], 0x13, 'AA'.codeUnits)
        ]),
      ]));
      expect(policy.compareNames(left, right), isFalse);
    });
  });
}
