import 'constants.dart';
import 'errors.dart';

/// Immutable formatting configuration for pretty JSON serialization.
final class SerializerConfig {
  factory SerializerConfig({
    int indentSize = defaultIndentSize,
    String indentChar = defaultIndentChar,
    bool sortKeys = false,
    bool trailingNewline = false,
  }) {
    if (indentSize < minIndentSize ||
        indentSize > maxIndentSize ||
        !allowedIndentChars.contains(indentChar)) {
      throw const JsonSerializerException.invalidConfig();
    }
    return SerializerConfig._(
      indentSize: indentSize,
      indentChar: indentChar,
      sortKeys: sortKeys,
      trailingNewline: trailingNewline,
    );
  }

  const SerializerConfig._({
    required this.indentSize,
    required this.indentChar,
    required this.sortKeys,
    required this.trailingNewline,
  });

  /// Canonical default formatting configuration.
  static const SerializerConfig defaults = SerializerConfig._(
    indentSize: defaultIndentSize,
    indentChar: defaultIndentChar,
    sortKeys: false,
    trailingNewline: false,
  );

  final int indentSize;
  final String indentChar;
  final bool sortKeys;
  final bool trailingNewline;

  @override
  bool operator ==(Object other) =>
      identical(this, other) ||
      other is SerializerConfig &&
          other.indentSize == indentSize &&
          other.indentChar == indentChar &&
          other.sortKeys == sortKeys &&
          other.trailingNewline == trailingNewline;

  @override
  int get hashCode =>
      Object.hash(indentSize, indentChar, sortKeys, trailingNewline);
}
