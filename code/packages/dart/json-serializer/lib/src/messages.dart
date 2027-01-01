/// Static, payload-blind diagnostics for D20 `json-serializer`.
///
/// Standing Rule #20: Every error identifier, message, and placeholder lives in
/// this module so operational code never echoes caller JSON payloads.
library;

/// Machine-readable error identifiers.
const String errorIdInvalidConfig = 'invalid-config';
const String errorIdNonFiniteNumber = 'non-finite-number';
const String errorIdInvalidString = 'invalid-string';
const String errorIdNestingTooDeep = 'nesting-too-deep';
const String errorIdOutputTooLarge = 'output-too-large';

/// Static payload-blind diagnostic messages.
const String messageInvalidConfig = 'Invalid JSON serializer configuration.';
const String messageNonFiniteNumber =
    'Cannot serialize non-finite JSON number.';
const String messageInvalidString =
    'Cannot serialize string with unpaired UTF-16 surrogates.';
const String messageNestingTooDeep =
    'JSON nesting depth exceeds maximum allowed serialization limit.';
const String messageOutputTooLarge =
    'Serialized JSON output exceeds maximum allowed size budget.';

/// Redacted placeholders for payload confidentiality (CWE-209).
const String redactedPlaceholder = '<redacted>';
const String invalidPlaceholder = '<invalid>';
