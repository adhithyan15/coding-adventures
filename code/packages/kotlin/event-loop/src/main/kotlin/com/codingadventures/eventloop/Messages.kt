package com.codingadventures.eventloop

/** Static payload-blind diagnostic messages for event-loop. */
object Messages {
    const val INVALID_BUDGET: String = "Invalid event-loop iteration budget"
    const val MAX_SOURCES_EXCEEDED: String = "Maximum event-loop sources exceeded"
    const val MAX_HANDLERS_EXCEEDED: String = "Maximum event-loop handlers exceeded"
    const val MAX_QUEUE_EXCEEDED: String = "Maximum event-loop queue events exceeded"
    const val ITERATION_BUDGET_EXCEEDED: String = "Event-loop iteration budget exceeded"
    const val INVALID_INPUT: String = "Invalid null event-loop input or callback result"
}
