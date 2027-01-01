/// Static, payload-blind diagnostics for D20 `json-value`.
///
/// Standing Rule #20: Every error identifier, message, and placeholder lives in
/// this module so operational code never echoes caller JSON payloads.
library;

/// Machine-readable error identifiers.
const String errorIdInvalidSyntax = 'invalid-syntax';
const String errorIdInvalidAst = 'invalid-ast';
const String errorIdInvalidString = 'invalid-string';
const String errorIdInvalidNumber = 'invalid-number';
const String errorIdNestingTooDeep = 'nesting-too-deep';
const String errorIdBudgetExceeded = 'budget-exceeded';
const String errorIdUnsupportedNativeType = 'unsupported-native-type';
const String errorIdNonStringObjectKey = 'non-string-object-key';
const String errorIdCyclicStructure = 'cyclic-structure';

/// Static payload-blind diagnostic messages.
const String messageInvalidSyntax = 'Invalid JSON syntax.';
const String messageInvalidAst = 'Unexpected JSON AST structure or token.';
const String messageInvalidString = 'Invalid JSON string or escape sequence.';
const String messageInvalidNumber = 'Invalid RFC 8259 JSON number.';
const String messageNestingTooDeep =
    'JSON nesting depth exceeds maximum allowed limit.';
const String messageBudgetExceeded = 'JSON input exceeds allowed size budget.';
const String messageUnsupportedNativeType =
    'Unsupported native value type for JSON conversion.';
const String messageNonStringObjectKey = 'JSON object keys must be strings.';
const String messageCyclicStructure =
    'Cyclic reference detected during JSON conversion.';

/// Redacted placeholders for payload confidentiality (CWE-209).
const String redactedPlaceholder = '<redacted>';
const String invalidPlaceholder = '<invalid>';
