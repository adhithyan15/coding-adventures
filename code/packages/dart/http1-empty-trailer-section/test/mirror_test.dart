/// Mirror tests for `coding_adventures_http1_empty_trailer_section`:
/// the reference
/// `http1-empty-trailer-section/tests/http1_empty_trailer_section.rs`
/// suite, ported 1:1.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_empty_trailer_section/http1_empty_trailer_section.dart';
import 'package:test/test.dart';

Uint8List _bytes(List<int> values) => Uint8List.fromList(values);

void main() {
  test('decodes_exact_empty_section_and_borrowed_remainder', () {
    final section =
        decodeHttp1EmptyTrailerSection(_bytes('\r\nnext'.codeUnits));
    expect(section.encodedSection, orderedEquals('\r\n'.codeUnits));
    expect(section.remainder, orderedEquals('next'.codeUnits));
    final debug = section.toString();
    expect(debug.contains('next'), isFalse);
    expect(debug.contains('[REDACTED]'), isTrue);
  });

  test('distinguishes_incomplete_and_invalid_line_endings', () {
    final cases = [
      ('', const IncompleteSection()),
      ('\r', const IncompleteSection()),
      ('\n', const InvalidLineEnding()),
      ('\rX', const InvalidLineEnding()),
    ];
    for (final (text, expected) in cases) {
      expect(() => decodeHttp1EmptyTrailerSection(_bytes(text.codeUnits)),
          throwsA(expected));
    }
  });

  test('rejects_trailer_fields_without_waiting_for_their_terminator', () {
    for (final text in ['X', 'Name: value\r\n\r\n']) {
      expect(() => decodeHttp1EmptyTrailerSection(_bytes(text.codeUnits)),
          throwsA(const TrailerFieldsUnsupported()));
    }
  });

  test('stable_errors_never_echo_input', () {
    final errors = [
      const IncompleteSection(),
      const InvalidLineEnding(),
      const TrailerFieldsUnsupported(),
    ];
    for (final error in errors) {
      expect(error.toString().isNotEmpty, isTrue);
      expect(error.toString().contains('secret'), isFalse);
    }
  });
}
