const String exceptionPrefix = 'BrainfuckError';

const String errorIdUnmatchedBracket = 'BRAINFUCK_UNMATCHED_BRACKET';
const String errorIdNestingLimit = 'BRAINFUCK_NESTING_LIMIT';
const String errorIdSourceTooLarge = 'BRAINFUCK_SOURCE_TOO_LARGE';
const String errorIdInvalidBudget = 'BRAINFUCK_INVALID_BUDGET';
const String errorIdInvalidByteInput = 'BRAINFUCK_INVALID_BYTE_INPUT';
const String errorIdTapeBounds = 'BRAINFUCK_TAPE_BOUNDS';
const String errorIdStepLimitExceeded = 'BRAINFUCK_STEP_LIMIT_EXCEEDED';
const String errorIdOutputLimitExceeded = 'BRAINFUCK_OUTPUT_LIMIT_EXCEEDED';

const String msgUnmatchedBracket =
    'Brainfuck program contains an unmatched bracket.';
const String msgNestingLimit =
    'Brainfuck loop nesting depth exceeded the supported limit.';
const String msgSourceTooLarge =
    'Brainfuck source length exceeded the maximum allowed rune count.';
const String msgInvalidBudget =
    'Brainfuck execution budget is outside allowed bounds.';
const String msgInvalidByteInput =
    'Brainfuck input contains a value outside the unsigned byte range.';
const String msgTapeBounds =
    'Brainfuck program accessed a cell outside tape bounds.';
const String msgStepLimitExceeded =
    'Brainfuck program exceeded its configured step limit.';
const String msgOutputLimitExceeded =
    'Brainfuck program exceeded its configured output byte limit.';
