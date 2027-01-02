package com.codingadventures.dartmouthbasiclexer;

public final class Messages {
    public static final String EXCEPTION_PREFIX = "DartmouthBasicLexerException";

    public static final String CODE_NULL_INPUT = "DBL-001";
    public static final String CODE_SOURCE_TOO_LARGE = "DBL-002";
    public static final String CODE_INVALID_SURROGATES = "DBL-003";
    public static final String CODE_LEXICAL_ERROR = "DBL-004";
    public static final String CODE_GRAMMAR_LOAD_FAILED = "DBL-005";

    public static final String MSG_NULL_INPUT = "Input must not be null.";
    public static final String MSG_SOURCE_TOO_LARGE = "Source length exceeds maximum allowed limit.";
    public static final String MSG_INVALID_SURROGATES = "Source contains unpaired UTF-16 surrogates.";
    public static final String MSG_LEXICAL_ERROR = "Source contains unrecognized lexical input.";
    public static final String MSG_GRAMMAR_LOAD_FAILED = "Failed to load bundled Dartmouth BASIC token grammar.";

    private Messages() {}
}
