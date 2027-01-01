package com.codingadventures.brainfuck

/** Closed error-kind taxonomy matching brainfuck-interpreter-v1. */
enum class ErrorKind(val wireName: String) {
    UNMATCHED_BRACKET("unmatched-bracket"),
    NESTING_LIMIT("nesting-limit"),
    SOURCE_TOO_LARGE("source-too-large"),
    INVALID_BUDGET("invalid-budget"),
    INVALID_INPUT("invalid-input"),
    TAPE_BOUNDS("Trap.Bounds"),
    STEP_LIMIT_EXCEEDED("stepLimit"),
    OUTPUT_LIMIT_EXCEEDED("outputLimit"),
}

/** Closed exception hierarchy with static payload-blind diagnostics. */
sealed class BrainfuckException(
    val kind: ErrorKind,
    message: String,
) : RuntimeException(message) {
    class UnmatchedBracketException(
        val line: Int,
        val column: Int,
    ) : BrainfuckException(ErrorKind.UNMATCHED_BRACKET, Messages.UNMATCHED_BRACKET) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class NestingLimitException :
        BrainfuckException(ErrorKind.NESTING_LIMIT, Messages.NESTING_LIMIT) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class SourceTooLargeException :
        BrainfuckException(ErrorKind.SOURCE_TOO_LARGE, Messages.SOURCE_TOO_LARGE) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class InvalidBudgetException :
        BrainfuckException(ErrorKind.INVALID_BUDGET, Messages.INVALID_BUDGET) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class InvalidInputException :
        BrainfuckException(ErrorKind.INVALID_INPUT, Messages.INVALID_INPUT) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class TapeBoundsException(partialStdout: ByteArray?) :
        BrainfuckException(ErrorKind.TAPE_BOUNDS, Messages.TAPE_BOUNDS) {
        private val bytes: ByteArray = partialStdout?.copyOf() ?: ByteArray(0)

        fun partialStdout(): ByteArray = bytes.copyOf()

        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class StepLimitExceededException(partialStdout: ByteArray?) :
        BrainfuckException(ErrorKind.STEP_LIMIT_EXCEEDED, Messages.STEP_LIMIT_EXCEEDED) {
        private val bytes: ByteArray = partialStdout?.copyOf() ?: ByteArray(0)

        fun partialStdout(): ByteArray = bytes.copyOf()

        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class OutputLimitExceededException(partialStdout: ByteArray?) :
        BrainfuckException(ErrorKind.OUTPUT_LIMIT_EXCEEDED, Messages.OUTPUT_LIMIT_EXCEEDED) {
        private val bytes: ByteArray = partialStdout?.copyOf() ?: ByteArray(0)

        fun partialStdout(): ByteArray = bytes.copyOf()

        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }
}
