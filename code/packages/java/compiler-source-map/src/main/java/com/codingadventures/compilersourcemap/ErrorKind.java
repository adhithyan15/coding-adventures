package com.codingadventures.compilersourcemap;

/** Closed error-kind taxonomy matching compiler-source-map-v1. */
public enum ErrorKind {
    INVALID_POSITION("invalidPosition"),
    INVALID_IDENTIFIER("invalidIdentifier"),
    INVALID_SPAN("invalidSpan"),
    INVALID_PASS_NAME("invalidPassName"),
    CONFLICTING_MAPPING("conflictingMapping"),
    BUDGET_EXCEEDED("budgetExceeded");

    private final String wireName;

    ErrorKind(String wireName) {
        this.wireName = wireName;
    }

    public String wireName() {
        return wireName;
    }
}
