package com.codingadventures.brainfuck;

/** Closed error-kind taxonomy matching brainfuck-interpreter-v1. */
public enum ErrorKind {
    UNMATCHED_BRACKET("unmatched-bracket"),
    NESTING_LIMIT("nesting-limit"),
    SOURCE_TOO_LARGE("source-too-large"),
    INVALID_BUDGET("invalid-budget"),
    INVALID_INPUT("invalid-input"),
    TAPE_BOUNDS("Trap.Bounds"),
    STEP_LIMIT_EXCEEDED("stepLimit"),
    OUTPUT_LIMIT_EXCEEDED("outputLimit");

    private final String wireName;

    ErrorKind(String wireName) {
        this.wireName = wireName;
    }

    public String wireName() {
        return wireName;
    }
}
