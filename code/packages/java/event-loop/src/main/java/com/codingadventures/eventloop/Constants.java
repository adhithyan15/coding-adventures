package com.codingadventures.eventloop;

/** Centralized resource limits and iteration bounds for event-loop. */
public final class Constants {
    public static final int MAX_SOURCES = 1024;
    public static final int MAX_HANDLERS = 1024;
    public static final int MAX_QUEUE_EVENTS = 65_536;
    public static final int DEFAULT_MAX_ITERATIONS = 100_000;
    public static final int MAX_ITERATIONS_LIMIT = 1_000_000;
    public static final int MIN_ITERATIONS = 1;

    private Constants() {}
}
