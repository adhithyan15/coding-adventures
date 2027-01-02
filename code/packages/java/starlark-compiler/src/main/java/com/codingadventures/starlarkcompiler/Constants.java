package com.codingadventures.starlarkcompiler;

/** Centralized STP01 constants, masks, shifts, and table sizes. */
public final class Constants {
    public static final int SCHEMA_VERSION = 1;
    public static final String PROFILE_ID = "standalone-provider-v1";

    public static final int MIN_BYTE_VALUE = 0x00;
    public static final int MAX_BYTE_VALUE = 0xFF;
    public static final int HIGH_NIBBLE_SHIFT = 4;

    public static final int EXPECTED_CATEGORY_COUNT = 12;
    public static final int EXPECTED_OPCODE_COUNT = 61;
    public static final int EXPECTED_DECODE_COUNT = 256;
    public static final int EXPECTED_HOLE_COUNT = 195;
    public static final int EXPECTED_OPERATOR_COUNT = 34;
    public static final int EXPECTED_UNKNOWN_LOOKUP_COUNT = 8;

    public static final int EXPECTED_BINARY_COUNT = 12;
    public static final int EXPECTED_COMPARE_COUNT = 8;
    public static final int EXPECTED_AUGMENTED_ASSIGN_COUNT = 12;
    public static final int EXPECTED_UNARY_COUNT = 2;

    private Constants() {}
}
