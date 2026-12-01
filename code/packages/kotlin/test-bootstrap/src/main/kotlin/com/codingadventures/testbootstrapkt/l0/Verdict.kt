package com.codingadventures.testbootstrapkt.l0

import com.codingadventures.testbootstrap.l0.Verdict as JVerdict
import com.codingadventures.testbootstrapkt.tfv.TfvValue

/**
 * The L0 verdict core (TF01 section 3, TF01g section 5.2).
 *
 * Core functions are pure: they never throw, never print, and never read
 * configuration. Each returns [Pass] or [Fail].
 *
 * [Fail] intentionally accepts arbitrary [failureId] strings (including
 * `null` or unregistered IDs) so [Suite] can enforce the closed 15-ID
 * vocabulary at the TAP serialisation boundary even for hand-constructed
 * verdicts returned from test callbacks.
 */
sealed interface Verdict {
    val isPass: Boolean

    /** Test check passed. */
    data object Pass : Verdict {
        override val isPass: Boolean get() = true
    }

    /** Test check failed with a protocol failure ID and diagnostic message. */
    data class Fail(val failureId: String?, val message: String?) : Verdict {
        override val isPass: Boolean get() = false
    }

    companion object {
        val PASS: Pass = Pass

        fun pass(): Pass = Pass

        fun fail(failureId: String?, message: String?): Fail = Fail(failureId, message)

        /**
         * Pure TF01 section 3.1 deep equality verdict.
         *
         * Delegates to the shared JVM verdict core so NaN canonicalisation,
         * `-0.0 != +0.0`, and TFV error formatting match Java byte for byte.
         */
        fun deepEqual(actual: TfvValue, expected: TfvValue): Verdict =
            fromJava(JVerdict.deepEqual(actual.toJava(), expected.toJava()))

        /**
         * Pure TF01 section 3.2 error-identity verdict.
         *
         * - `raised == null` -> `Fail("no-error", ...)`
         * - `raised == expectedId` -> `Pass`
         * - otherwise -> `Fail("wrong-error", ...)`
         */
        fun errorIs(raised: String?, expectedId: String): Verdict =
            fromJava(JVerdict.errorIs(raised, expectedId))

        internal fun fromJava(j: JVerdict): Verdict =
            when (j) {
                is JVerdict.Pass -> Pass
                is JVerdict.Fail -> Fail(j.failureId(), j.message())
            }
    }
}
