package com.codingadventures.dartmouthbasicparser;

public final class Messages {
    public static final String EXCEPTION_PREFIX = "DartmouthBasicParseException";

    public static final String CODE_NULL_INPUT = "DBP-001";
    public static final String CODE_SOURCE_TOO_LARGE = "DBP-002";
    public static final String CODE_INVALID_SURROGATES = "DBP-003";
    public static final String CODE_LEXICAL_ERROR = "DBP-004";
    public static final String CODE_TOKEN_COUNT_EXCEEDED = "DBP-005";
    public static final String CODE_NESTING_TOO_DEEP = "DBP-006";
    public static final String CODE_SYNTAX_ERROR = "DBP-007";
    public static final String CODE_GRAMMAR_LOAD_FAILED = "DBP-008";

    public static final String MSG_NULL_INPUT = "Input must not be null.";
    public static final String MSG_SOURCE_TOO_LARGE = "Source length exceeds maximum allowed limit.";
    public static final String MSG_INVALID_SURROGATES = "Source contains unpaired UTF-16 surrogates.";
    public static final String MSG_LEXICAL_ERROR = "Source contains unrecognized lexical input.";
    public static final String MSG_TOKEN_COUNT_EXCEEDED = "Token count exceeds maximum allowed limit.";
    public static final String MSG_NESTING_TOO_DEEP = "Expression nesting depth exceeds maximum allowed limit.";
    public static final String MSG_SYNTAX_ERROR = "Input does not conform to Dartmouth BASIC syntax.";
    public static final String MSG_GRAMMAR_LOAD_FAILED = "Failed to load bundled Dartmouth BASIC parser grammar.";

    private Messages() {}
}
