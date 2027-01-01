package com.codingadventures.compilersourcemap;

/** Centralized limits and character-class bounds for compiler-source-map. */
public final class Constants {
    public static final int MAX_SAFE_INT32 = 0x7FFF_FFFF;
    public static final int MAX_FILE_LENGTH = 1024;
    public static final int MAX_PASS_NAME_LENGTH = 256;
    public static final int MAX_ENTRIES_PER_SEGMENT = 65_536;
    public static final int MAX_IR_IDS_PER_ENTRY = 4096;
    public static final int MAX_OPTIMIZER_PASSES = 128;
    public static final int MAX_COMPOSITE_FAN_OUT = 65_536;

    public static final int MIN_LINE_OR_COLUMN = 1;
    public static final int MIN_NON_NEGATIVE = 0;

    public static final int CHAR_NUL = 0x00;
    public static final int HIGH_SURROGATE_START = 0xD800;
    public static final int HIGH_SURROGATE_END = 0xDBFF;
    public static final int LOW_SURROGATE_START = 0xDC00;
    public static final int LOW_SURROGATE_END = 0xDFFF;

    private Constants() {}
}
