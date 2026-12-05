package com.codingadventures.testbootstrapkt.l0

import com.codingadventures.testbootstrap.l0.FailureIds as JFailureIds

/*
 * Closed TF01 section 5.3 failure-ID vocabulary (15 registered IDs).
 *
 *   L0   (6): not-deep-equal, no-error, wrong-error, panic, corpus-mismatch, corpus-malformed
 *   PBT  (4): property-counterexample, property-exhausted, property-timeout, property-panic
 *   Fuzz (5): fuzz-crash, fuzz-timeout, fuzz-oom, fuzz-leak, fuzz-panic
 *
 * Lives in `.l0` so it never collides with PBT's `FailureId` or Fuzz's
 * `FuzzFailureId` in the root package.
 */
object FailureIds {
    const val NOT_DEEP_EQUAL: String = JFailureIds.NOT_DEEP_EQUAL
    const val NO_ERROR: String = JFailureIds.NO_ERROR
    const val WRONG_ERROR: String = JFailureIds.WRONG_ERROR
    const val PANIC: String = JFailureIds.PANIC
    const val CORPUS_MISMATCH: String = JFailureIds.CORPUS_MISMATCH
    const val CORPUS_MALFORMED: String = JFailureIds.CORPUS_MALFORMED

    /** The six L0 bootstrap failure IDs, in specification order. */
    val L0_FAILURE_IDS: List<String> = JFailureIds.L0_FAILURE_IDS

    /** All fifteen registered TF01/VER05/VER06 failure IDs. */
    val REGISTERED_FAILURE_IDS: List<String> = JFailureIds.REGISTERED_FAILURE_IDS

    /**
     * True iff [candidate] is one of the 15 registered protocol failure IDs.
     * Rejects `null`, empty strings, whitespace, case mismatches, and homoglyphs.
     */
    fun isRegisteredFailureId(candidate: String?): Boolean =
        JFailureIds.isRegisteredFailureId(candidate)
}
