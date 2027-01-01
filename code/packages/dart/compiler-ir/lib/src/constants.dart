/// Named constants and domain bounds for the BF03 core-text-v1 compiler IR.
///
/// Standing Rule #20: All magic numbers, limits, and canonical format tokens
/// are isolated in this module.
library;

/// Semantic version of the Dart compiler IR package.
const String compilerIrPackageVersion = '0.1.0';

/// Canonical BF03 profile identifier.
const String coreProfileName = 'core-text-v1';

/// Expected IR schema/profile version integer.
const int expectedIrVersion = 1;

/// Maximum number of `.data` declarations per program.
const int maxDataDecls = 32;

/// Maximum number of instructions per program.
const int maxInstructions = 256;

/// Maximum number of operands per instruction.
const int maxOperandsPerInstruction = 3;

/// Maximum number of commas allowed in an instruction operand body.
const int maxOperandCommas = maxOperandsPerInstruction - 1;

/// Minimum and maximum `.data` buffer size in bytes.
const int minDataSize = 0;
const int maxDataSize = 65535;

/// Minimum and maximum `.data` fill initializer byte value.
const int minDataInit = 0;
const int maxDataInit = 255;

/// Minimum and maximum virtual register index.
const int minRegisterIndex = 0;
const int maxRegisterIndex = 65535;

/// Minimum and maximum 32-bit signed immediate integer value.
const int minImmediateValue = -2147483648;
const int maxImmediateValue = 2147483647;

/// Sentinel instruction ID reserved exclusively for LABEL and COMMENT.
const int metadataSentinelId = -1;

/// Minimum and maximum ordinary instruction ID.
const int minOrdinaryId = 0;
const int maxOrdinaryId = 2147483647;

/// Exhausted next-counter observation immediately following [maxOrdinaryId].
const int exhaustedNextId = 2147483648;

/// Minimum and maximum count for `coreIdSequence`.
const int minIdSequenceCount = 0;
const int maxIdSequenceCount = 256;

/// Minimum and maximum ASCII identifier length.
const int minLabelLength = 1;
const int maxLabelLength = 64;

/// Minimum and maximum COMMENT payload length.
const int minCommentLength = 1;
const int maxCommentLength = 256;

/// Printable ASCII bounds (inclusive).
const int minPrintableAscii = 0x20;
const int maxPrintableAscii = 0x7E;

/// Line feed ASCII code unit (`\n`).
const int lineFeedCodeUnit = 0x0A;

/// Disallowed ASCII characters inside COMMENT payloads.
const int spaceCodeUnit = 0x20;
const int hashCodeUnit = 0x23;
const int semicolonCodeUnit = 0x3B;
const int colonCodeUnit = 0x3A;

/// Maximum UTF-8 byte length for source and rendered canonical text.
const int maxTextBytes = 65536;

/// Maximum line count (LF occurrences) permitted in canonical source text.
const int maxTextLines = 1024;

/// Right-padding width for opcode names when operands are present.
const int opcodePadWidth = 11;

/// Maximum byte length when reading conformance corpus files.
const int maxCorpusBytes = 1048576;

/// Maximum nesting depth permitted in decoded JSON inputs.
const int maxJsonDepth = 16;

/// Maximum total visited values and map keys permitted in decoded JSON inputs.
const int maxJsonVisitedValues = 100000;

/// UTF-16 surrogate code-unit bounds for Unicode scalar validation.
const int highSurrogateMin = 0xD800;
const int highSurrogateMax = 0xDBFF;
const int lowSurrogateMin = 0xDC00;
const int lowSurrogateMax = 0xDFFF;

/// UTF-8 scalar byte-width thresholds.
const int utf8OneByteMax = 0x7F;
const int utf8TwoByteMax = 0x7FF;
const int utf8TwoByteWidth = 2;
const int utf8ThreeByteWidth = 3;
const int utf8FourByteWidth = 4;

/// Canonical text prefixes and delimiters.
const String directiveVersionPrefix = '.version ';
const String directiveDataPrefix = '.data ';
const String directiveEntryPrefix = '.entry ';
const String instructionIndent = '  ';
const String commentPrefix = '  ; ';
const String idCommentSeparator = '  ; #';
const String operandSeparator = ', ';
const String registerPrefix = 'v';
const String labelSuffix = ':';
const String lineFeed = '\n';

/// Closed JSON keys for BF03 DTO admission.
const Set<String> programJsonKeys = <String>{
  'version',
  'entry',
  'data',
  'instructions',
};
const Set<String> dataJsonKeys = <String>{'label', 'size', 'init'};
const Set<String> instructionJsonKeys = <String>{'op', 'operands', 'id'};
const Set<String> registerJsonKeys = <String>{'kind', 'index'};
const Set<String> immediateJsonKeys = <String>{'kind', 'value'};
const Set<String> labelJsonKeys = <String>{'kind', 'name'};
const Set<String> textJsonKeys = <String>{'kind', 'value'};

/// Operand kind tag strings.
const String operandKindRegister = 'register';
const String operandKindImmediate = 'immediate';
const String operandKindLabel = 'label';
const String operandKindText = 'text';
const String operandKindRegisterOrImmediate = 'register|immediate';

/// Canonical ASCII regular expressions.
final RegExp coreNamePattern = RegExp(r'^[A-Za-z_][A-Za-z0-9_]{0,63}$');
final RegExp coreRegisterNamePattern = RegExp(r'^v[0-9]+$');
final RegExp canonicalIntPattern = RegExp(r'^(?:0|-?[1-9][0-9]*)$');
final RegExp canonicalUnsignedPattern = RegExp(r'^(?:0|[1-9][0-9]*)$');
