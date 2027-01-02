const String exceptionPrefix = 'CompilerSourceMapException';
const String redactedValue = '<redacted>';
const String invalidValue = '<invalid>';

const String errorIdInvalidPosition = 'COMPILER_SOURCE_MAP_INVALID_POSITION';
const String errorIdInvalidIdentifier = 'COMPILER_SOURCE_MAP_INVALID_ID';
const String errorIdInvalidSpan = 'COMPILER_SOURCE_MAP_INVALID_SPAN';
const String errorIdInvalidPassName = 'COMPILER_SOURCE_MAP_INVALID_PASS_NAME';
const String errorIdConflictingMapping =
    'COMPILER_SOURCE_MAP_CONFLICTING_MAPPING';
const String errorIdBudgetExceeded = 'COMPILER_SOURCE_MAP_BUDGET_EXCEEDED';

const String msgInvalidPosition =
    'Source position $invalidValue violates path or range constraints.';
const String msgInvalidIdentifier =
    'Source-map identifier $invalidValue is outside the supported integer range.';
const String msgInvalidSpan =
    'Machine-code span $invalidValue is negative or overflows 32-bit bounds.';
const String msgInvalidPassName =
    'Optimizer pass name $redactedValue violates validation constraints.';
const String msgConflictingMapping =
    'Optimizer pass cannot mix mapping and deletion for the same identifier.';
const String msgBudgetExceeded =
    'Source-map structure or composite query exceeded configured budget limits.';
