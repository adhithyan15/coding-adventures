package com.codingadventures.markovchain

/** Closed error-kind taxonomy matching markov-chain-v1. */
enum class ErrorKind(val wireName: String) {
    INVALID_ORDER("invalidOrder"),
    INVALID_SMOOTHING("invalidSmoothing"),
    INVALID_LENGTH("invalidLength"),
    INVALID_DRAW("invalidDraw"),
    SEED_TOO_SHORT("seedTooShort"),
    UNKNOWN_STATE("unknownState"),
    NOT_ERGODIC("notErgodic"),
    RESOURCE_LIMIT_EXCEEDED("resourceLimitExceeded"),
}

/** Closed exception hierarchy with static payload-blind diagnostics. */
sealed class MarkovChainException(
    val kind: ErrorKind,
    message: String,
) : RuntimeException(message) {
    class InvalidOrderException :
        MarkovChainException(ErrorKind.INVALID_ORDER, Messages.INVALID_ORDER) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class InvalidSmoothingException :
        MarkovChainException(ErrorKind.INVALID_SMOOTHING, Messages.INVALID_SMOOTHING) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class InvalidLengthException :
        MarkovChainException(ErrorKind.INVALID_LENGTH, Messages.INVALID_LENGTH) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class InvalidDrawException :
        MarkovChainException(ErrorKind.INVALID_DRAW, Messages.INVALID_DRAW) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class SeedTooShortException :
        MarkovChainException(ErrorKind.SEED_TOO_SHORT, Messages.SEED_TOO_SHORT) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class UnknownStateException :
        MarkovChainException(ErrorKind.UNKNOWN_STATE, Messages.UNKNOWN_STATE) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class NotErgodicException :
        MarkovChainException(ErrorKind.NOT_ERGODIC, Messages.NOT_ERGODIC) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }

    class ResourceLimitExceededException :
        MarkovChainException(ErrorKind.RESOURCE_LIMIT_EXCEEDED, Messages.RESOURCE_LIMIT_EXCEEDED) {
        private companion object {
            const val serialVersionUID: Long = 1L
        }
    }
}
