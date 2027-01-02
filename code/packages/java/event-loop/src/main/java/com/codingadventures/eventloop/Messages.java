package com.codingadventures.eventloop;

/** Static payload-blind diagnostic messages for event-loop. */
public final class Messages {
    public static final String INVALID_BUDGET = "Invalid event-loop iteration budget";
    public static final String MAX_SOURCES_EXCEEDED = "Maximum event-loop sources exceeded";
    public static final String MAX_HANDLERS_EXCEEDED = "Maximum event-loop handlers exceeded";
    public static final String MAX_QUEUE_EXCEEDED = "Maximum event-loop queue events exceeded";
    public static final String ITERATION_BUDGET_EXCEEDED = "Event-loop iteration budget exceeded";
    public static final String INVALID_INPUT = "Invalid null event-loop input or callback result";

    private Messages() {}
}
