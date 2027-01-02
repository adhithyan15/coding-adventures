package com.codingadventures.eventloop;

/** Closed error-kind taxonomy matching event-loop-v1. */
public enum ErrorKind {
    INVALID_BUDGET("invalidBudget"),
    MAX_SOURCES_EXCEEDED("maxSourcesExceeded"),
    MAX_HANDLERS_EXCEEDED("maxHandlersExceeded"),
    MAX_QUEUE_EXCEEDED("maxQueueExceeded"),
    ITERATION_BUDGET_EXCEEDED("iterationBudgetExceeded"),
    INVALID_INPUT("invalidInput");

    private final String wireName;

    ErrorKind(String wireName) {
        this.wireName = wireName;
    }

    public String wireName() {
        return wireName;
    }
}
