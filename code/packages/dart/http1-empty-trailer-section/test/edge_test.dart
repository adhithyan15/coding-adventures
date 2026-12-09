/// Edge tests: exact diagnostics, value semantics, first/second
/// byte tables, and borrow pinning.
library;

import 'dart:typed_data';

import 'package:coding_adventures_http1_empty_trailer_section/http1_empty_trailer_section.dart';
import 'package:test/test.dart';

void main() {
  test('error_message_text', () {
    expect(const IncompleteSection().toString(),
        'incomplete HTTP empty trailer section');
    expect(const InvalidLineEnding().toString(),
        'invalid HTTP empty trailer-section line ending');
    expect(const TrailerFieldsUnsupported().toString(),
        'HTTP trailer fields are unsupported');
  });

  test('error_value_semantics', () {
    expect(const IncompleteSection(), const IncompleteSection());
    expect(const InvalidLineEnding(), const InvalidLineEnding());
    expect(const TrailerFieldsUnsupported(), const TrailerFieldsUnsupported());
    expect(const IncompleteSection(), isNot(const InvalidLineEnding()));
    expect(const InvalidLineEnding(), isNot(const TrailerFieldsUnsupported()));
    expect(
        const IncompleteSection().hashCode, const IncompleteSection().hashCode);
    expect(
        const InvalidLineEnding().hashCode, const InvalidLineEnding().hashCode);
    expect(const TrailerFieldsUnsupported().hashCode,
        const TrailerFieldsUnsupported().hashCode);
  });

  test('value_rendering_borrows_and_empty_remainder', () {
    final input = Uint8List.fromList('\r\nnext'.codeUnits);
    final section = decodeHttp1EmptyTrailerSection(input);
    expect(
        section.toString(),
        'Http1EmptyTrailerSection { encoded_section: "[REDACTED]", '
        'remainder: "[REDACTED]" }');
    // Views borrow: mutating the input is visible through them.
    input[2] = 'X'.codeUnitAt(0);
    expect(section.remainder[0], 'X'.codeUnitAt(0));
    // A bare terminator leaves an empty remainder.
    final bare =
        decodeHttp1EmptyTrailerSection(Uint8List.fromList('\r\n'.codeUnits));
    expect(bare.encodedSection, orderedEquals('\r\n'.codeUnits));
    expect(bare.remainder, isEmpty);
  });

  test('first_byte_table', () {
    // Every non-CR, non-LF first byte is rejected from the single
    // byte alone, without waiting for a terminator.
    for (final first in [0x00, 0x09, 0x20, 0x41, 0x58, 0x7f, 0x80, 0xff]) {
      expect(() => decodeHttp1EmptyTrailerSection(Uint8List.fromList([first])),
          throwsA(const TrailerFieldsUnsupported()));
    }
    expect(() => decodeHttp1EmptyTrailerSection(Uint8List.fromList([0x0a])),
        throwsA(const InvalidLineEnding()));
    expect(() => decodeHttp1EmptyTrailerSection(Uint8List.fromList([0x0d])),
        throwsA(const IncompleteSection()));
  });

  test('second_byte_table', () {
    // Only LF completes the terminator; anything else (including
    // a second CR) is an invalid ending.
    for (final second in [0x00, 0x0d, 0x20, 0x41, 0xff]) {
      expect(
          () => decodeHttp1EmptyTrailerSection(
              Uint8List.fromList([0x0d, second])),
          throwsA(const InvalidLineEnding()));
    }
    final section = decodeHttp1EmptyTrailerSection(
        Uint8List.fromList([0x0d, 0x0a, 0x0d, 0x0a]));
    expect(section.encodedSection, orderedEquals([0x0d, 0x0a]));
    expect(section.remainder, orderedEquals([0x0d, 0x0a]));
  });
}
