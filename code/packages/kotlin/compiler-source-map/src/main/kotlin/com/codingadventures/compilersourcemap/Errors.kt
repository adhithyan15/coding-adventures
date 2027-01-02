package com.codingadventures.compilersourcemap

/** Closed error-kind taxonomy matching compiler-source-map-v1. */
enum class ErrorKind(val wireName: String) {
    INVALID_POSITION("invalidPosition"),
    INVALID_IDENTIFIER("invalidIdentifier"),
    INVALID_SPAN("invalidSpan"),
    INVALID_PASS_NAME("invalidPassName"),
    CONFLICTING_MAPPING("conflictingMapping"),
    BUDGET_EXCEEDED("budgetExceeded"),
}

/** Closed exception hierarchy with static payload-blind diagnostics. */
sealed class CompilerSourceMapException(
    val kind: ErrorKind,
    message: String,
) : RuntimeException(message) {
    class InvalidPositionException :
        CompilerSourceMapException(ErrorKind.INVALID_POSITION, Messages.INVALID_POSITION) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class InvalidIdentifierException :
        CompilerSourceMapException(ErrorKind.INVALID_IDENTIFIER, Messages.INVALID_IDENTIFIER) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class InvalidSpanException :
        CompilerSourceMapException(ErrorKind.INVALID_SPAN, Messages.INVALID_SPAN) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class InvalidPassNameException :
        CompilerSourceMapException(ErrorKind.INVALID_PASS_NAME, Messages.INVALID_PASS_NAME) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class ConflictingMappingException :
        CompilerSourceMapException(ErrorKind.CONFLICTING_MAPPING, Messages.CONFLICTING_MAPPING) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class BudgetExceededException :
        CompilerSourceMapException(ErrorKind.BUDGET_EXCEEDED, Messages.BUDGET_EXCEEDED) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }
}
