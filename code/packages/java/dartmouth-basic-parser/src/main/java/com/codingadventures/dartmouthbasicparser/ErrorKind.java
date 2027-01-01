package com.codingadventures.dartmouthbasicparser;

public enum ErrorKind {
    NULL_INPUT,
    SOURCE_TOO_LARGE,
    INVALID_SURROGATES,
    LEXICAL_ERROR,
    TOKEN_COUNT_EXCEEDED,
    NESTING_TOO_DEEP,
    SYNTAX_ERROR,
    GRAMMAR_LOAD_FAILED
}
