const String exceptionPrefix = 'DartmouthBasicParseException';

const String errorIdSourceTooLarge = 'DARTMOUTH_BASIC_SOURCE_TOO_LARGE';
const String errorIdInvalidSurrogates = 'DARTMOUTH_BASIC_INVALID_SURROGATES';
const String errorIdLexicalError = 'DARTMOUTH_BASIC_LEXICAL_ERROR';
const String errorIdTokenCountExceeded = 'DARTMOUTH_BASIC_TOKEN_COUNT_EXCEEDED';
const String errorIdNestingTooDeep = 'DARTMOUTH_BASIC_NESTING_TOO_DEEP';
const String errorIdSyntaxError = 'DARTMOUTH_BASIC_SYNTAX_ERROR';

const String msgSourceTooLarge =
    'Dartmouth BASIC source exceeds the maximum allowed length.';
const String msgInvalidSurrogates =
    'Dartmouth BASIC source contains an unpaired UTF-16 surrogate code unit.';
const String msgLexicalError =
    'Dartmouth BASIC source contains an invalid lexical token.';
const String msgTokenCountExceeded =
    'Dartmouth BASIC token stream exceeds the maximum allowed count.';
const String msgNestingTooDeep =
    'Dartmouth BASIC input nests deeper than the maximum supported limit.';
const String msgSyntaxError =
    'Dartmouth BASIC source failed syntax validation.';
