package com.codingadventures.starlarkcompiler

/** Centralized STP01 constants, masks, shifts, and table sizes. */
object Constants {
    const val SCHEMA_VERSION: Int = 1
    const val PROFILE_ID: String = "standalone-provider-v1"

    const val MIN_BYTE_VALUE: Int = 0x00
    const val MAX_BYTE_VALUE: Int = 0xFF
    const val HIGH_NIBBLE_SHIFT: Int = 4

    const val EXPECTED_CATEGORY_COUNT: Int = 12
    const val EXPECTED_OPCODE_COUNT: Int = 61
    const val EXPECTED_DECODE_COUNT: Int = 256
    const val EXPECTED_HOLE_COUNT: Int = 195
    const val EXPECTED_OPERATOR_COUNT: Int = 34
    const val EXPECTED_UNKNOWN_LOOKUP_COUNT: Int = 8

    const val EXPECTED_BINARY_COUNT: Int = 12
    const val EXPECTED_COMPARE_COUNT: Int = 8
    const val EXPECTED_AUGMENTED_ASSIGN_COUNT: Int = 12
    const val EXPECTED_UNARY_COUNT: Int = 2
}
