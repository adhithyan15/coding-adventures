package com.codingadventures.brainfuck;

/** Centralized interpreter limits, tape geometry, and command opcodes. */
public final class Constants {
    public static final int TAPE_SIZE = 30_000;
    public static final int CELL_MASK = 0xFF;
    public static final int EOF_BYTE_VALUE = 0;
    public static final int NEWLINE_RUNE = '\n';

    public static final int INITIAL_LINE = 1;
    public static final int INITIAL_COLUMN = 1;
    public static final int INITIAL_POINTER = 0;
    public static final int INITIAL_INDEX = 0;
    public static final int INITIAL_STEPS = 0;
    public static final int STEP_INCREMENT = 1;
    public static final int NO_JUMP_TARGET = -1;

    public static final int MAX_LOOP_NESTING = 83;
    public static final int MAX_SOURCE_RUNES = 1_000_000;
    public static final int DEFAULT_MAX_STEPS = 10_000_000;
    public static final int MAX_STEPS_LIMIT = 100_000_000;
    public static final int DEFAULT_MAX_OUTPUT_BYTES = 1_048_576;
    public static final int MAX_OUTPUT_BYTES_LIMIT = 16_777_216;
    public static final int MIN_BUDGET = 1;
    public static final int MIN_OUTPUT_BUDGET = 0;

    public static final int CMD_RIGHT = '>';
    public static final int CMD_LEFT = '<';
    public static final int CMD_INC = '+';
    public static final int CMD_DEC = '-';
    public static final int CMD_OUT = '.';
    public static final int CMD_IN = ',';
    public static final int CMD_OPEN = '[';
    public static final int CMD_CLOSE = ']';

    private Constants() {}
}
