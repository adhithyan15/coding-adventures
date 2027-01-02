package com.codingadventures.eventloop

/** Closed error-kind taxonomy matching event-loop-v1. */
enum class ErrorKind(val wireName: String) {
    INVALID_BUDGET("invalidBudget"),
    MAX_SOURCES_EXCEEDED("maxSourcesExceeded"),
    MAX_HANDLERS_EXCEEDED("maxHandlersExceeded"),
    MAX_QUEUE_EXCEEDED("maxQueueExceeded"),
    ITERATION_BUDGET_EXCEEDED("iterationBudgetExceeded"),
    INVALID_INPUT("invalidInput"),
}

/** Closed exception hierarchy with static payload-blind diagnostics. */
sealed class EventLoopException(
    val kind: ErrorKind,
    message: String,
) : RuntimeException(message) {
    class InvalidBudgetException :
        EventLoopException(ErrorKind.INVALID_BUDGET, Messages.INVALID_BUDGET) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class MaxSourcesExceededException :
        EventLoopException(ErrorKind.MAX_SOURCES_EXCEEDED, Messages.MAX_SOURCES_EXCEEDED) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class MaxHandlersExceededException :
        EventLoopException(ErrorKind.MAX_HANDLERS_EXCEEDED, Messages.MAX_HANDLERS_EXCEEDED) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class MaxQueueExceededException :
        EventLoopException(ErrorKind.MAX_QUEUE_EXCEEDED, Messages.MAX_QUEUE_EXCEEDED) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class IterationBudgetExceededException :
        EventLoopException(ErrorKind.ITERATION_BUDGET_EXCEEDED, Messages.ITERATION_BUDGET_EXCEEDED) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class InvalidInputException :
        EventLoopException(ErrorKind.INVALID_INPUT, Messages.INVALID_INPUT) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }
}
