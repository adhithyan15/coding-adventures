/// Corpus tests for `coding_adventures_tls13_hkdf_label`:
/// the versioned `cases.json` replay (6 valid + 5 invalid),
/// including the comparator mutation checks.
library;

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:coding_adventures_tls13_hkdf_label/tls13_hkdf_label.dart';
import 'package:test/test.dart';

const int _sentinel = 0xa5;

Uint8List unhex(String hex) => Uint8List.fromList([
      for (var i = 0; i < hex.length; i += 2)
        int.parse(hex.substring(i, i + 2), radix: 16)
    ]);

Map<String, dynamic> corpus() => jsonDecode(
      File('test/fixtures/cases.json').readAsStringSync(),
    ) as Map<String, dynamic>;

List<Map<String, dynamic>> namedCases(
  Map<String, dynamic> corpus,
  String name,
) =>
    (corpus[name] as List).cast<Map<String, dynamic>>();

HkdfLabelError expectedError(Map<String, dynamic> case_) {
  switch (case_['expected_error'] as String) {
    case 'EmptyLabel':
      return HkdfLabelError.emptyLabel;
    case 'LabelTooLong':
      return HkdfLabelError.labelTooLong;
    case 'ContextTooLong':
      return HkdfLabelError.contextTooLong;
    default:
      throw StateError('unknown error category');
  }
}

Uint8List encodeSubject(
  Map<String, dynamic> case_,
  Uint8List output,
) {
  final outputLength = case_['output_length'] as int;
  final label = unhex(case_['label_hex'] as String);
  final context = unhex(case_['context_hex'] as String);
  final framed = HkdfLabel(outputLength, label, context);
  expect(framed.outputLength, outputLength,
      reason: '${case_['id']} length accessor');
  expect(framed.label, label, reason: '${case_['id']} label accessor');
  expect(framed.context, context, reason: '${case_['id']} context accessor');
  final expectedLength = (case_['expected_hex'] as String).length ~/ 2;
  expect(framed.encodedLength, expectedLength,
      reason: '${case_['id']} encodedLength');
  return framed.encode(output);
}

void assertValidCase(Map<String, dynamic> case_) {
  final id = case_['id'] as String;
  final expected = unhex(case_['expected_hex'] as String);
  final excess = Uint8List.fromList(
    List.filled(expected.length + 4, _sentinel),
  );
  final encoded = encodeSubject(case_, excess);
  expect(encoded.length, expected.length, reason: '$id returned length');
  expect(encoded, expected, reason: '$id expected bytes');
  expect(excess.sublist(0, expected.length), expected,
      reason: '$id actual buffer prefix');
  expect(
    excess.sublist(expected.length),
    Uint8List.fromList(List.filled(4, _sentinel)),
    reason: '$id excess tail',
  );

  final exact = Uint8List.fromList(
    List.filled(expected.length, _sentinel),
  );
  final exactResult = encodeSubject(case_, exact);
  expect(exactResult, expected, reason: '$id exact capacity');
  expect(exact, expected, reason: '$id exact output');

  final short = Uint8List.fromList(
    List.filled(expected.length - 1, _sentinel),
  );
  final before = Uint8List.fromList(short);
  expect(
    () => encodeSubject(case_, short),
    throwsA(HkdfLabelError.outputTooSmall),
    reason: '$id short-buffer category',
  );
  expect(short, before, reason: '$id short-buffer atomicity');
}

void main() {
  group('corpus', () {
    test('metadata pins the normative source', () {
      final data = corpus();
      expect(data['schema'], 'tls13-hkdf-label-corpus-v1');
      expect(data['normative_baseline'], 'RFC 9846 §7.1');
      expect(namedCases(data, 'valid_cases'), hasLength(6));
      expect(namedCases(data, 'invalid_cases'), hasLength(5));
      for (final case_ in [
        ...namedCases(data, 'valid_cases'),
        ...namedCases(data, 'invalid_cases'),
      ]) {
        final provenance = case_['provenance'] as Map<String, dynamic>;
        expect(provenance['rfc'], 'RFC 9846');
        expect(provenance['section'], '7.1');
      }
    });

    test('public encoder matches every independently derived valid case', () {
      final data = corpus();
      for (final case_ in namedCases(data, 'valid_cases')) {
        assertValidCase(case_);
      }
    });

    test('public constructor returns the expected stable error category', () {
      final data = corpus();
      for (final case_ in namedCases(data, 'invalid_cases')) {
        final label = unhex(case_['label_hex'] as String);
        final context = unhex(case_['context_hex'] as String);
        expect(
          () => HkdfLabel(case_['output_length'] as int, label, context),
          throwsA(expectedError(case_)),
          reason: '${case_['id']} category',
        );
      }
    });

    test('comparator rejects field mutations at their offsets', () {
      final data = corpus();
      final case_ = namedCases(data, 'valid_cases')
          .firstWhere((c) => c['id'] == 'asymmetric-u16-and-two-context-bytes');
      final expected = unhex(case_['expected_hex'] as String);
      final actual =
          Uint8List.fromList(List.filled(expected.length, _sentinel));
      encodeSubject(case_, actual);

      // Byte-order mutation surfaces at offset 0.
      final wrongEndian = Uint8List.fromList(actual);
      final swap = wrongEndian[0];
      wrongEndian[0] = wrongEndian[1];
      wrongEndian[1] = swap;
      expect(wrongEndian, isNot(expected));
      expect(wrongEndian[0], 0x34);
      expect(expected[0], 0x12);

      // Field mutations flip exactly their offsets.
      const labelOffset = 9;
      final label = unhex(case_['label_hex'] as String);
      final contextLengthOffset = labelOffset + label.length;
      final contextOffset = contextLengthOffset + 1;
      for (final entry in {
        'prefixed-label length': 2,
        'namespace prefix': 3,
        'caller label': labelOffset,
        'context length': contextLengthOffset,
        'context payload': contextOffset,
      }.entries) {
        final mutated = Uint8List.fromList(actual);
        mutated[entry.value] ^= 1;
        expect(mutated, isNot(expected), reason: entry.key);
        expect(mutated[entry.value], expected[entry.value] ^ 1);
      }

      // Length mutations change the length.
      expect(
        actual.sublist(0, actual.length - 1).length,
        expected.length - 1,
      );
      expect(
        Uint8List.fromList([...actual, 0]).length,
        expected.length + 1,
      );
    });
  });
}
