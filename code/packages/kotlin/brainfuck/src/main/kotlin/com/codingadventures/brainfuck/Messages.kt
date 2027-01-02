package com.codingadventures.brainfuck

/** Static payload-blind diagnostic messages for the Brainfuck interpreter. */
object Messages {
    const val UNMATCHED_BRACKET: String = "Unmatched loop bracket"
    const val NESTING_LIMIT: String = "Loop nesting limit exceeded"
    const val SOURCE_TOO_LARGE: String = "Source exceeds maximum rune count"
    const val INVALID_BUDGET: String = "Invalid interpreter execution budget"
    const val INVALID_INPUT: String = "Invalid null interpreter input"
    const val TAPE_BOUNDS: String = "Tape pointer accessed out of bounds"
    const val STEP_LIMIT_EXCEEDED: String = "Execution step limit exceeded"
    const val OUTPUT_LIMIT_EXCEEDED: String = "Output byte limit exceeded"
}
