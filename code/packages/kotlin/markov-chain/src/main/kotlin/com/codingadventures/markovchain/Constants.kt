package com.codingadventures.markovchain

/** Centralized DT28 Markov-chain bounds and numerical tolerances. */
object Constants {
    const val MIN_ORDER: Int = 1
    const val MAX_ORDER: Int = 32
    const val MAX_STATES: Int = 4096
    const val MAX_CONTEXTS: Int = 65_536
    const val MAX_SEQUENCE_LENGTH: Int = 100_000
    const val MAX_GENERATE_LENGTH: Int = 100_000
    const val MIN_SMOOTHING: Double = 0.0
    const val MAX_SMOOTHING: Double = 1.0e6
    const val MAX_POWER_ITERATIONS: Int = 10_000
    const val CONVERGENCE_TOLERANCE: Double = 1.0e-10
    const val ROW_SUM_TOLERANCE: Double = 1.0e-9
    const val MIN_LENGTH: Int = 0
    const val MIN_DRAW: Double = 0.0
    const val MAX_DRAW_EXCLUSIVE: Double = 1.0
    const val APERIODIC_PERIOD: Int = 1
}
