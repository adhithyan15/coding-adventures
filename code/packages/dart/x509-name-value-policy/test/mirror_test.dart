/// Mirror tests for `coding_adventures_x509_name_value_policy`:
/// every reference test transcribed, plus rendering and
/// equality coverage for each kind, both error wrappers, and
/// the entry and policy values.
library;

import 'dart:convert';
import 'dart:typed_data';

import 'package:coding_adventures_der_asn1/der_asn1.dart';
import 'package:coding_adventures_x509_name/x509_name.dart';
import 'package:coding_adventures_x509_name_value_policy/x509_name_value_policy.dart';
import 'package:test/test.dart';

List<BigInt> _arcs(List<int> arcs) =>
    [for (final arc in arcs) BigInt.from(arc)];

final _commonName = _arcs([2, 5, 4, 3]);
final _countryName = _arcs([2, 5, 4, 6]);
final _serialNumber = _arcs([2, 5, 4, 5]);

const _commonNameOid = [0x55, 0x04, 0x03];
const _countryNameOid = [0x55, 0x04, 0x06];
const _serialNumberOid = [0x55, 0x04, 0x05];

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

X509NameValuePolicyEntry _entry(
        List<BigInt> attributeType, X509NameValueComparisonRule rule) =>
    X509NameValuePolicyEntry(attributeType, rule);

void main() {
  group('reference mirrors', () {
    test('validates empty invalid duplicate and over limit policy data', () {
      final empty = X509NameValuePolicy([]);
      final emptyNameEncoding = _name([]);
      final emptyName = _decode(emptyNameEncoding);
      expect(empty.compareNames(emptyName, emptyName), isTrue);

      for (final invalid in [
        <int>[],
        [3, 1],
        [1, 40],
      ]) {
        final entries = [
          X509NameValuePolicyEntry(
              _arcs(invalid), X509NameValueComparisonRule.exactDer)
        ];
        try {
          X509NameValuePolicy(entries);
          fail('expected X509NameValuePolicyDefinitionError');
        } on X509NameValuePolicyDefinitionError catch (e) {
          expect(e.kind, const InvalidAttributeType());
        }
      }

      final duplicate = [
        _entry(_commonName, X509NameValueComparisonRule.exactDer),
        _entry(_commonName, X509NameValueComparisonRule.directoryStringScalar),
      ];
      try {
        X509NameValuePolicy(duplicate);
        fail('expected X509NameValuePolicyDefinitionError');
      } on X509NameValuePolicyDefinitionError catch (e) {
        expect(e.kind, const DuplicateAttributeType());
      }

      final tooMany = [
        for (var suffix = 0; suffix <= maxX509NameValuePolicyEntries; suffix++)
          X509NameValuePolicyEntry(
              _arcs([2, 999, suffix]), X509NameValueComparisonRule.exactDer)
      ];
      try {
        X509NameValuePolicy(tooMany);
        fail('expected X509NameValuePolicyDefinitionError');
      } on X509NameValuePolicyDefinitionError catch (e) {
        expect(e.kind, const TooManyEntries());
      }
    });

    test('selects exact der and directory string rules from policy data', () {
      final entries = [
        _entry(_commonName, X509NameValueComparisonRule.directoryStringScalar),
        _entry(_serialNumber, X509NameValueComparisonRule.exactDer),
      ];
      final policy = X509NameValuePolicy(entries);
      expect(policy.entries.length, 2);
      expect(policy.entries[0], entries[0]);
      expect(policy.entries[1], entries[1]);

      final leftEncoding = _name([
        _rdn([
          _attribute(_commonNameOid, 0x0c, 'Alpha'.codeUnits),
          _attribute(_serialNumberOid, 0x13, '42'.codeUnits),
        ]),
      ]);
      final rightEncoding = _name([
        _rdn([
          _attribute(_commonNameOid, 0x13, 'Alpha'.codeUnits),
          _attribute(_serialNumberOid, 0x13, '42'.codeUnits),
        ]),
      ]);
      expect(policy.compareNames(_decode(leftEncoding), _decode(rightEncoding)),
          isTrue);

      final serialReencoded = _name([
        _rdn([
          _attribute(_commonNameOid, 0x13, 'Alpha'.codeUnits),
          _attribute(_serialNumberOid, 0x0c, '42'.codeUnits),
        ]),
      ]);
      expect(
          policy.compareNames(_decode(leftEncoding), _decode(serialReencoded)),
          isFalse,
          reason: 'exact-DER policy includes the value tag');
    });

    test(
        'compares directory strings across supported encodings but not case or space',
        () {
      final entries = [
        _entry(_commonName, X509NameValueComparisonRule.directoryStringScalar),
      ];
      final policy = X509NameValuePolicy(entries);
      final utf8Encoding = _name([
        _rdn([_attribute(_commonNameOid, 0x0c, utf8.encode('Aé'))])
      ]);
      final bmpEncoding = _name([
        _rdn([
          _attribute(_commonNameOid, 0x1e, [0x00, 0x41, 0x00, 0xe9])
        ]),
      ]);
      expect(policy.compareNames(_decode(utf8Encoding), _decode(bmpEncoding)),
          isTrue);

      for (final value in [
        utf8.encode('aé'),
        utf8.encode('A aé'),
      ]) {
        final mismatch = _name([
          _rdn([_attribute(_commonNameOid, 0x0c, value)])
        ]);
        expect(policy.compareNames(_decode(utf8Encoding), _decode(mismatch)),
            isFalse);
      }
    });

    test('rejects unconfigured attribute types in either name before matching',
        () {
      final entries = [
        _entry(_commonName, X509NameValueComparisonRule.directoryStringScalar),
      ];
      final policy = X509NameValuePolicy(entries);
      final configuredEncoding = _name([
        _rdn([_attribute(_commonNameOid, 0x0c, 'A'.codeUnits)])
      ]);
      final unconfiguredEncoding = _name([
        _rdn([_attribute(_countryNameOid, 0x13, 'US'.codeUnits)])
      ]);
      final configured = _decode(configuredEncoding);
      final unconfigured = _decode(unconfiguredEncoding);

      for (final result in [
        () => policy.compareNames(unconfigured, configured),
        () => policy.compareNames(configured, unconfigured),
      ]) {
        try {
          result();
          fail('expected X509NameValueComparisonError');
        } on X509NameValueComparisonError catch (e) {
          expect(e.kind, const UnconfiguredAttributeType());
        }
      }
    });

    test('rejects malformed and unmapped directory strings in either name', () {
      final entries = [
        _entry(_commonName, X509NameValueComparisonRule.directoryStringScalar),
      ];
      final policy = X509NameValuePolicy(entries);
      final validEncoding = _name([
        _rdn([_attribute(_commonNameOid, 0x0c, 'A'.codeUnits)])
      ]);
      final malformedEncoding = _name([
        _rdn([_attribute(_commonNameOid, 0x16, 'A'.codeUnits)])
      ]);
      final teletexEncoding = _name([
        _rdn([_attribute(_commonNameOid, 0x14, 'A'.codeUnits)])
      ]);
      final valid = _decode(validEncoding);
      final malformed = _decode(malformedEncoding);
      final teletex = _decode(teletexEncoding);

      for (final result in [
        () => policy.compareNames(malformed, valid),
        () => policy.compareNames(valid, malformed),
      ]) {
        try {
          result();
          fail('expected X509NameValueComparisonError');
        } on X509NameValueComparisonError catch (e) {
          expect(e.kind, const InvalidDirectoryString());
        }
      }
      for (final result in [
        () => policy.compareNames(teletex, valid),
        () => policy.compareNames(valid, teletex),
      ]) {
        try {
          result();
          fail('expected X509NameValueComparisonError');
        } on X509NameValueComparisonError catch (e) {
          expect(e.kind, const ComparisonUnsupportedTeletexString());
        }
      }
    });

    test(
        'preflight errors win over structural mismatch and remain payload free',
        () {
      final entries = [
        _entry(_commonName, X509NameValueComparisonRule.directoryStringScalar),
      ];
      final policy = X509NameValuePolicy(entries);
      final leftEncoding = _name([
        _rdn([_attribute(_countryNameOid, 0x13, 'SECRET'.codeUnits)])
      ]);
      final rightEncoding = _name([]);
      try {
        policy.compareNames(_decode(leftEncoding), _decode(rightEncoding));
        fail('expected X509NameValueComparisonError');
      } on X509NameValueComparisonError catch (e) {
        expect(e.kind, const UnconfiguredAttributeType());
        expect(e.toString(), isNot(contains('SECRET')));
      }
    });

    test('preserves unordered rdn matching for repeated attribute types', () {
      final entries = [
        _entry(_commonName, X509NameValueComparisonRule.directoryStringScalar),
      ];
      final policy = X509NameValuePolicy(entries);
      final leftEncoding = _name([
        _rdn([
          _attribute(_commonNameOid, 0x0c, 'A'.codeUnits),
          _attribute(_commonNameOid, 0x0c, 'B'.codeUnits),
        ]),
      ]);
      final rightEncoding = _name([
        _rdn([
          _attribute(_commonNameOid, 0x13, 'B'.codeUnits),
          _attribute(_commonNameOid, 0x13, 'A'.codeUnits),
        ]),
      ]);
      expect(policy.compareNames(_decode(leftEncoding), _decode(rightEncoding)),
          isTrue);

      final duplicateEncoding = _name([
        _rdn([
          _attribute(_commonNameOid, 0x13, 'A'.codeUnits),
          _attribute(_commonNameOid, 0x13, 'A'.codeUnits),
        ]),
      ]);
      expect(
          policy.compareNames(
              _decode(leftEncoding), _decode(duplicateEncoding)),
          isFalse);
    });

    test('exact der rule treats teletex and non directory values as opaque',
        () {
      final entries = [
        _entry(_serialNumber, X509NameValueComparisonRule.exactDer)
      ];
      final policy = X509NameValuePolicy(entries);
      final encoding = _name([
        _rdn([
          _attribute(_serialNumberOid, 0x04, [0xde, 0xad, 0xbe, 0xef])
        ]),
      ]);
      final decoded = _decode(encoding);
      expect(policy.compareNames(decoded, decoded), isTrue);

      final teletexEncoding = _name([
        _rdn([
          _attribute(_serialNumberOid, 0x14, [0x80, 0x41])
        ]),
      ]);
      final teletex = _decode(teletexEncoding);
      expect(policy.compareNames(teletex, teletex), isTrue);
    });

    test('entry accessors expose only caller policy data', () {
      final entry = _entry(_countryName, X509NameValueComparisonRule.exactDer);
      expect(entry.attributeType, orderedEquals(_countryName));
      expect(entry.rule, X509NameValueComparisonRule.exactDer);
    });
  });

  group('kinds', () {
    test('renderings carry the reference Display text', () {
      final definitionCases = <X509NameValuePolicyDefinitionErrorKind, String>{
        const TooManyEntries():
            'X.509 Name value policy definition error TooManyEntries',
        const InvalidAttributeType():
            'X.509 Name value policy definition error InvalidAttributeType',
        const DuplicateAttributeType():
            'X.509 Name value policy definition error DuplicateAttributeType',
      };
      definitionCases.forEach((kind, rendering) {
        expect(X509NameValuePolicyDefinitionError(kind).toString(), rendering);
      });
      final comparisonCases = <X509NameValueComparisonErrorKind, String>{
        const UnconfiguredAttributeType():
            'X.509 Name value comparison error UnconfiguredAttributeType',
        const InvalidDirectoryString():
            'X.509 Name value comparison error InvalidDirectoryString',
        const ComparisonUnsupportedTeletexString():
            'X.509 Name value comparison error UnsupportedTeletexString',
      };
      comparisonCases.forEach((kind, rendering) {
        expect(X509NameValueComparisonError(kind).toString(), rendering);
      });
    });

    test('equality and hash codes follow the variant', () {
      const definition = [
        TooManyEntries(),
        InvalidAttributeType(),
        DuplicateAttributeType(),
      ];
      for (var i = 0; i < definition.length; i++) {
        for (var j = 0; j < definition.length; j++) {
          expect(definition[i] == definition[j], i == j);
        }
        expect(definition[i].hashCode, definition[i].hashCode);
        expect(definition[i] == 'x', isFalse);
      }
      expect(
          X509NameValuePolicyDefinitionError(const TooManyEntries()) ==
              X509NameValuePolicyDefinitionError(const TooManyEntries()),
          isTrue);
      expect(
          X509NameValuePolicyDefinitionError(const TooManyEntries()).hashCode,
          X509NameValuePolicyDefinitionError(const TooManyEntries()).hashCode);
      expect(
          X509NameValuePolicyDefinitionError(const TooManyEntries()) ==
              X509NameValuePolicyDefinitionError(const InvalidAttributeType()),
          isFalse);
      expect(X509NameValuePolicyDefinitionError(const TooManyEntries()) == 'x',
          isFalse);

      const comparison = [
        UnconfiguredAttributeType(),
        InvalidDirectoryString(),
        ComparisonUnsupportedTeletexString(),
      ];
      for (var i = 0; i < comparison.length; i++) {
        for (var j = 0; j < comparison.length; j++) {
          expect(comparison[i] == comparison[j], i == j);
        }
        expect(comparison[i].hashCode, comparison[i].hashCode);
        expect(comparison[i] == 'x', isFalse);
      }
      expect(
          X509NameValueComparisonError(const UnconfiguredAttributeType()) ==
              X509NameValueComparisonError(const UnconfiguredAttributeType()),
          isTrue);
      expect(
          X509NameValueComparisonError(const UnconfiguredAttributeType())
              .hashCode,
          X509NameValueComparisonError(const UnconfiguredAttributeType())
              .hashCode);
      expect(
          X509NameValueComparisonError(const UnconfiguredAttributeType()) ==
              X509NameValueComparisonError(const InvalidDirectoryString()),
          isFalse);
      expect(
          X509NameValueComparisonError(const UnconfiguredAttributeType()) ==
              'x',
          isFalse);
    });
  });

  group('values', () {
    test('renderings match the reference derived Debug', () {
      final entry = _entry(
          _commonName, X509NameValueComparisonRule.directoryStringScalar);
      expect(entry.toString(),
          'X509NameValuePolicyEntry { attribute_type: [2, 5, 4, 3], rule: DirectoryStringScalar }');
      final policy = X509NameValuePolicy([
        entry,
        _entry(_serialNumber, X509NameValueComparisonRule.exactDer),
      ]);
      expect(policy.toString(),
          'X509NameValuePolicy { entries: [X509NameValuePolicyEntry { attribute_type: [2, 5, 4, 3], rule: DirectoryStringScalar }, X509NameValuePolicyEntry { attribute_type: [2, 5, 4, 5], rule: ExactDer }] }');
    });

    test('entries compare by arcs and rule', () {
      final base = _entry(
          _commonName, X509NameValueComparisonRule.directoryStringScalar);
      expect(
          base,
          _entry(
              _commonName, X509NameValueComparisonRule.directoryStringScalar));
      expect(
          base.hashCode,
          _entry(_commonName, X509NameValueComparisonRule.directoryStringScalar)
              .hashCode);
      expect(base,
          isNot(_entry(_commonName, X509NameValueComparisonRule.exactDer)));
      expect(
          base,
          isNot(_entry(_countryName,
              X509NameValueComparisonRule.directoryStringScalar)));
      expect(base == 'x', isFalse);
    });

    test('policies compare by entries', () {
      final base = X509NameValuePolicy([
        _entry(_commonName, X509NameValueComparisonRule.directoryStringScalar),
      ]);
      expect(
          base,
          X509NameValuePolicy([
            _entry(
                _commonName, X509NameValueComparisonRule.directoryStringScalar),
          ]));
      expect(
          base.hashCode,
          X509NameValuePolicy([
            _entry(
                _commonName, X509NameValueComparisonRule.directoryStringScalar),
          ]).hashCode);
      expect(base, isNot(X509NameValuePolicy([])));
      expect(
          base,
          isNot(X509NameValuePolicy([
            _entry(_commonName, X509NameValueComparisonRule.exactDer),
          ])));
      expect(base == 'x', isFalse);
    });
  });
}
