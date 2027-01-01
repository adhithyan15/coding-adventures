package com.codingadventures.brainfuck;

/** Static payload-blind diagnostic messages for the Brainfuck interpreter. */
public final class Messages {
    public static final String UNMATCHED_BRACKET = "Unmatched loop bracket";
    public static final String NESTING_LIMIT = "Loop nesting limit exceeded";
    public static final String SOURCE_TOO_LARGE = "Source exceeds maximum rune count";
    public static final String INVALID_BUDGET = "Invalid interpreter execution budget";
    public static final String INVALID_INPUT = "Invalid null interpreter input";
    public static final String TAPE_BOUNDS = "Tape pointer accessed out of bounds";
    public static final String STEP_LIMIT_EXCEEDED = "Execution step limit exceeded";
    public static final String OUTPUT_LIMIT_EXCEEDED = "Output byte limit exceeded";

    private Messages() {}
}
