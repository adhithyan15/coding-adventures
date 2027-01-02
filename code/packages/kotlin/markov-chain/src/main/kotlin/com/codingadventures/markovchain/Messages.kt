package com.codingadventures.markovchain

/** Static payload-blind diagnostic messages for DT28 markov-chain. */
object Messages {
    const val INVALID_ORDER: String = "Invalid Markov chain order"
    const val INVALID_SMOOTHING: String = "Invalid smoothing parameter"
    const val INVALID_LENGTH: String = "Invalid generation length"
    const val INVALID_DRAW: String = "Invalid sampling draw"
    const val SEED_TOO_SHORT: String = "Seed or context shorter than chain order"
    const val UNKNOWN_STATE: String = "Unknown or invalid state or context"
    const val NOT_ERGODIC: String = "Markov chain is not ergodic"
    const val RESOURCE_LIMIT_EXCEEDED: String = "Markov chain resource limit exceeded"
}
