/// The parse error type.
library;

/// A failure to parse Twig source into a [Program].
///
/// Carries the 1-based line / column where the problem was detected —
/// always known (the extractor always has a source position, and the
/// lexer reports its own).
final class TwigParseError implements Exception {
  const TwigParseError(
      {required this.message, required this.line, required this.column});

  /// A human-readable description of what went wrong.
  final String message;

  /// The 1-based line where the problem was detected.
  final int line;

  /// The 1-based column where the problem was detected.
  final int column;

  @override
  bool operator ==(Object other) =>
      other is TwigParseError &&
      other.message == message &&
      other.line == line &&
      other.column == column;

  @override
  int get hashCode => Object.hash(message, line, column);

  @override
  String toString() => 'TwigParseError at $line:$column: $message';
}
