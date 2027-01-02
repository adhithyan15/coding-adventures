/// Named constants and safety bounds for D20 `json-serializer`.
///
/// Standing Rule #20: All limits, defaults, and formatting tokens are isolated
/// in this module.
library;

/// Semantic version of the Dart `json-serializer` package.
const String jsonSerializerPackageVersion = '0.1.0';

/// Default pretty-print indentation width.
const int defaultIndentSize = 2;

/// Minimum and maximum permitted pretty-print indentation width.
const int minIndentSize = 0;
const int maxIndentSize = 64;

/// Default and allowed indentation characters.
const String defaultIndentChar = ' ';
const Set<String> allowedIndentChars = <String>{' ', '\t'};

/// Maximum nesting depth permitted during serialization.
const int maxNestingDepth = 128;

/// Maximum visited JSON nodes/elements/keys during serialization.
const int maxVisitedNodes = 100000;

/// Maximum serialized output size in UTF-8 bytes (4 MiB).
const int maxOutputBytes = 4194304;

/// Maximum `BigInt` bit length allowed before decimal conversion (prevents
/// quadratic `toString()` DoS above ~4,932 decimal digits).
const int maxBigIntBitLength = 16384;

/// ASCII code units for JSON delimiters and RFC 8259 string escapes.
const int charBackspace = 0x08;
const int charTab = 0x09;
const int charLineFeed = 0x0A;
const int charFormFeed = 0x0C;
const int charCarriageReturn = 0x0D;
const int charDoubleQuote = 0x22;
const int charComma = 0x2C;
const int charColon = 0x3A;
const int charLeftBracket = 0x5B;
const int charBackslash = 0x5C;
const int charRightBracket = 0x5D;
const int charLeftBrace = 0x7B;
const int charRightBrace = 0x7D;

/// Bit-shift and nibble-mask constants for `\u00xx` control-char escaping.
const int hexNibbleShift = 4;
const int hexNibbleMask = 0xF;

/// Escaped control-character spellings.
const String escapedQuote = r'\"';
const String escapedBackslash = r'\\';
const String escapedBackspace = r'\b';
const String escapedFormFeed = r'\f';
const String escapedNewline = r'\n';
const String escapedCarriageReturn = r'\r';
const String escapedTab = r'\t';

/// Pretty-printing punctuation literals.
const String prettyArrayOpen = '[\n';
const String prettyObjectOpen = '{\n';
const String prettyCommaNewline = ',\n';
const String prettyColonSpace = ': ';

/// UTF-16 surrogate code-unit bounds.
const int highSurrogateMin = 0xD800;
const int highSurrogateMax = 0xDBFF;
const int lowSurrogateMin = 0xDC00;
const int lowSurrogateMax = 0xDFFF;

/// Control character upper bound (exclusive) for RFC 8259 string escaping.
const int controlCharLimit = 0x20;

/// UTF-8 byte-width thresholds.
const int utf8OneByteMax = 0x7F;
const int utf8TwoByteMax = 0x7FF;
const int utf8TwoByteWidth = 2;
const int utf8ThreeByteWidth = 3;
const int utf8FourByteWidth = 4;

/// Formatting literals.
const String literalNull = 'null';
const String literalTrue = 'true';
const String literalFalse = 'false';
const String literalEmptyArray = '[]';
const String literalEmptyObject = '{}';
const String hexDigits = '0123456789abcdef';
const String unicodeEscapePrefix = r'\u00';
const String lineFeed = '\n';
