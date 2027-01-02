package com.codingadventures.eventloop

/** Centralized resource limits and iteration bounds for event-loop. */
object Constants {
    const val MAX_SOURCES: Int = 1024
    const val MAX_HANDLERS: Int = 1024
    const val MAX_QUEUE_EVENTS: Int = 65_536
    const val DEFAULT_MAX_ITERATIONS: Int = 100_000
    const val MAX_ITERATIONS_LIMIT: Int = 1_000_000
    const val MIN_ITERATIONS: Int = 1
}
