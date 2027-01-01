/// Named constants and domain limits for D20 `json-value`.
///
/// Standing Rule #20: All numeric limits, token/rule identifiers, and regexes
/// are centralized in this module.
library;

/// Semantic version of the Dart `json-value` package.
const String jsonValuePackageVersion = '0.1.0';

/// Maximum UTF-8 source length accepted by [parse] (1 MiB).
const int maxSourceBytes = 1048576;

/// Maximum nesting depth for objects and arrays.
const int maxNestingDepth = 128;

/// Maximum visited nodes/elements/keys across AST and native conversions.
const int maxVisitedNodes = 100000;

/// Maximum RFC 8259 number lexeme length.
const int maxNumberLength = 4300;

/// UTF-16 surrogate code-unit bounds.
const int highSurrogateMin = 0xD800;
const int highSurrogateMax = 0xDBFF;
const int lowSurrogateMin = 0xDC00;
const int lowSurrogateMax = 0xDFFF;

/// Control character upper bound (exclusive) for RFC 8259 unescaped strings.
const int minUnescapedStringCodeUnit = 0x20;

/// ASCII code units for JSON delimiters and RFC 8259 string escapes.
const int charDoubleQuote = 0x22;
const int charSlash = 0x2F;
const int charLeftBracket = 0x5B;
const int charBackslash = 0x5C;
const int charRightBracket = 0x5D;
const int charLeftBrace = 0x7B;
const int charRightBrace = 0x7D;

const int charBackspace = 0x08;
const int charTab = 0x09;
const int charLineFeed = 0x0A;
const int charFormFeed = 0x0C;
const int charCarriageReturn = 0x0D;

const int charLowerB = 0x62;
const int charLowerF = 0x66;
const int charLowerN = 0x6E;
const int charLowerR = 0x72;
const int charLowerT = 0x74;
const int charLowerU = 0x75;

/// UTF-8 byte-width thresholds.
const int utf8OneByteMax = 0x7F;
const int utf8TwoByteMax = 0x7FF;
const int utf8TwoByteWidth = 2;
const int utf8ThreeByteWidth = 3;
const int utf8FourByteWidth = 4;

/// Unicode escape decoding constants.
const int hexEscapeDigits = 4;
const int hexRadix = 16;
const int astralPlaneBase = 0x10000;
const int surrogateShiftBits = 10;
const int surrogatePayloadMask = 0x3FF;

/// Grammar rule and token identifiers from `dart/json-parser` & `dart/json-lexer`.
const String ruleValue = 'value';
const String ruleObject = 'object';
const String rulePair = 'pair';
const String ruleArray = 'array';

const String tokenString = 'STRING';
const String tokenNumber = 'NUMBER';
const String tokenTrue = 'TRUE';
const String tokenFalse = 'FALSE';
const String tokenNull = 'NULL';

/// Strict RFC 8259 number syntax regex.
final RegExp rfc8259NumberPattern =
    RegExp(r'^-?(?:0|[1-9][0-9]*)(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?$');

/// Token identifying decimal or exponent syntax in a valid RFC 8259 number.
final RegExp decimalOrExponentPattern = RegExp(r'[.eE]');
