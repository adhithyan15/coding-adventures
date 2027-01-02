package com.codingadventures.brainfuck

/** Centralized interpreter limits, tape geometry, and command opcodes. */
object Constants {
    const val TAPE_SIZE: Int = 30_000
    const val CELL_MASK: Int = 0xFF
    const val EOF_BYTE_VALUE: Int = 0
    const val NEWLINE_RUNE: Int = '\n'.code

    const val INITIAL_LINE: Int = 1
    const val INITIAL_COLUMN: Int = 1
    const val INITIAL_POINTER: Int = 0
    const val INITIAL_INDEX: Int = 0
    const val INITIAL_STEPS: Int = 0
    const val STEP_INCREMENT: Int = 1
    const val NO_JUMP_TARGET: Int = -1

    const val MAX_LOOP_NESTING: Int = 83
    const val MAX_SOURCE_RUNES: Int = 1_000_000
    const val DEFAULT_MAX_STEPS: Int = 10_000_000
    const val MAX_STEPS_LIMIT: Int = 100_000_000
    const val DEFAULT_MAX_OUTPUT_BYTES: Int = 1_048_576
    const val MAX_OUTPUT_BYTES_LIMIT: Int = 16_777_216
    const val MIN_BUDGET: Int = 1
    const val MIN_OUTPUT_BUDGET: Int = 0

    const val CMD_RIGHT: Int = '>'.code
    const val CMD_LEFT: Int = '<'.code
    const val CMD_INC: Int = '+'.code
    const val CMD_DEC: Int = '-'.code
    const val CMD_OUT: Int = '.'.code
    const val CMD_IN: Int = ','.code
    const val CMD_OPEN: Int = '['.code
    const val CMD_CLOSE: Int = ']'.code
}
