package com.codingadventures.compilersourcemap

/** Centralized limits and character-class bounds for compiler-source-map. */
object Constants {
    const val MAX_SAFE_INT32: Int = 0x7FFF_FFFF
    const val MAX_FILE_LENGTH: Int = 1024
    const val MAX_PASS_NAME_LENGTH: Int = 256
    const val MAX_ENTRIES_PER_SEGMENT: Int = 65_536
    const val MAX_IR_IDS_PER_ENTRY: Int = 4096
    const val MAX_OPTIMIZER_PASSES: Int = 128
    const val MAX_COMPOSITE_FAN_OUT: Int = 65_536

    const val MIN_LINE_OR_COLUMN: Int = 1
    const val MIN_NON_NEGATIVE: Int = 0

    const val CHAR_NUL: Int = 0x00
    const val HIGH_SURROGATE_START: Int = 0xD800
    const val HIGH_SURROGATE_END: Int = 0xDBFF
    const val LOW_SURROGATE_START: Int = 0xDC00
    const val LOW_SURROGATE_END: Int = 0xDFFF
}
