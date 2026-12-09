/// Strict decoding of an empty HTTP/1 trailer section.
///
/// The Dart lane of the Rust `http1-empty-trailer-section`
/// crate. The zero-size chunk line is caller-owned; this
/// library accepts only the exact empty trailer-section
/// terminator and rejects every trailer field.
library;

import 'dart:typed_data';

/// One validated borrowed empty trailer section and unconsumed input.
///
/// Both views borrow the decoded input (never copied), like the
/// reference's borrows.
final class Http1EmptyTrailerSection {
  const Http1EmptyTrailerSection._({
    required this.encodedSection,
    required this.remainder,
  });

  final Uint8List encodedSection;
  final Uint8List remainder;

  /// Redacted rendering, byte-exact with the reference's `Debug`
  /// impl: no input bytes escape.
  @override
  String toString() =>
      'Http1EmptyTrailerSection { encoded_section: "[REDACTED]", '
      'remainder: "[REDACTED]" }';
}

/// Stable payload-free empty-section failures.
///
/// Thrown (rather than returned) following the lane convention
/// for the reference's `Result<_, Http1EmptyTrailerSectionError>`.
sealed class Http1EmptyTrailerSectionError implements Exception {
  const Http1EmptyTrailerSectionError();
}

final class IncompleteSection extends Http1EmptyTrailerSectionError {
  const IncompleteSection();

  @override
  bool operator ==(Object other) => other is IncompleteSection;

  @override
  int get hashCode => 0;

  @override
  String toString() => 'incomplete HTTP empty trailer section';
}

final class InvalidLineEnding extends Http1EmptyTrailerSectionError {
  const InvalidLineEnding();

  @override
  bool operator ==(Object other) => other is InvalidLineEnding;

  @override
  int get hashCode => 1;

  @override
  String toString() => 'invalid HTTP empty trailer-section line ending';
}

final class TrailerFieldsUnsupported extends Http1EmptyTrailerSectionError {
  const TrailerFieldsUnsupported();

  @override
  bool operator ==(Object other) => other is TrailerFieldsUnsupported;

  @override
  int get hashCode => 2;

  @override
  String toString() => 'HTTP trailer fields are unsupported';
}

/// Decode one exact CRLF representing an empty trailer section.
Http1EmptyTrailerSection decodeHttp1EmptyTrailerSection(Uint8List input) {
  if (input.isEmpty) {
    throw const IncompleteSection();
  }
  final first = input[0];
  if (first == 0x0a) {
    throw const InvalidLineEnding();
  }
  if (first != 0x0d) {
    throw const TrailerFieldsUnsupported();
  }
  if (input.length < 2) {
    throw const IncompleteSection();
  }
  if (input[1] != 0x0a) {
    throw const InvalidLineEnding();
  }

  return Http1EmptyTrailerSection._(
    encodedSection: Uint8List.view(input.buffer, input.offsetInBytes, 2),
    remainder:
        Uint8List.view(input.buffer, input.offsetInBytes + 2, input.length - 2),
  );
}
