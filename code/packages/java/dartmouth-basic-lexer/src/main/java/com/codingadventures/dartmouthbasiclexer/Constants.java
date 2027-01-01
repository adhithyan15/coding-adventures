package com.codingadventures.dartmouthbasiclexer;

public final class Constants {
    public static final int MAX_SOURCE_LENGTH = 1_048_576;

    public static final char HIGH_SURROGATE_START = 0xD800;
    public static final char HIGH_SURROGATE_END = 0xDBFF;
    public static final char LOW_SURROGATE_START = 0xDC00;
    public static final char LOW_SURROGATE_END = 0xDFFF;

    public static final String TOKEN_TYPE_NAME = "NAME";
    public static final String TOKEN_TYPE_NUMBER = "NUMBER";
    public static final String TOKEN_TYPE_LINE_NUM = "LINE_NUM";
    public static final String TOKEN_TYPE_NEWLINE = "NEWLINE";
    public static final String TOKEN_TYPE_KEYWORD = "KEYWORD";
    public static final String TOKEN_TYPE_UNKNOWN = "UNKNOWN";
    public static final String KEYWORD_REM = "REM";

    public static final String TOKENS_RESOURCE = "dartmouth_basic.tokens";
    public static final String TOKENS_SHA256 =
            "a6a22f56ab55330cb39febf2559142a40e4e3bb0d697c67a2ab419c5bf633779";

    private Constants() {}
}
