package com.codingadventures.dartmouthbasicparser;

import java.util.Set;

public final class Constants {
    public static final int MAX_SOURCE_LENGTH = 1_048_576;
    public static final int MAX_TOKEN_COUNT = 65_536;
    public static final int MAX_NESTING_DEPTH = 128;

    public static final char HIGH_SURROGATE_START = 0xD800;
    public static final char HIGH_SURROGATE_END = 0xDBFF;
    public static final char LOW_SURROGATE_START = 0xDC00;
    public static final char LOW_SURROGATE_END = 0xDFFF;

    public static final String TOKEN_TYPE_LPAREN = "LPAREN";
    public static final String TOKEN_TYPE_RPAREN = "RPAREN";
    public static final String TOKEN_TYPE_CARET = "CARET";
    public static final String TOKEN_TYPE_MINUS = "MINUS";
    public static final String TOKEN_TYPE_NUMBER = "NUMBER";
    public static final String TOKEN_TYPE_STRING = "STRING";
    public static final String TOKEN_TYPE_NAME = "NAME";
    public static final String TOKEN_TYPE_BUILTIN_FN = "BUILTIN_FN";
    public static final String TOKEN_TYPE_USER_FN = "USER_FN";
    public static final String TOKEN_TYPE_NEWLINE = "NEWLINE";
    public static final String TOKEN_TYPE_EOF = "EOF";

    public static final Set<String> EXPR_ATOM_TOKEN_TYPES = Set.of(
            TOKEN_TYPE_NUMBER,
            TOKEN_TYPE_STRING,
            TOKEN_TYPE_NAME,
            TOKEN_TYPE_BUILTIN_FN,
            TOKEN_TYPE_USER_FN);

    public static final String GRAMMAR_RESOURCE = "dartmouth_basic.grammar";
    public static final String GRAMMAR_SHA256 =
            "3aad87ff0db83b348f0d5f85176ea2478aef06e81327d72d66ce44fc4303f1b4";

    private Constants() {}
}
