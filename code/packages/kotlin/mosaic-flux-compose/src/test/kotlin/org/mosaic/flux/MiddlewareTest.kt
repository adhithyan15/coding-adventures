package org.mosaic.flux

import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict


private data class MwS(val v: Int = 0)

private class MwBump : MosaicAction<MwS> {
    override fun apply(state: MwS): MwS = state.copy(v = state.v + 1)
}

class MiddlewareTest {
    fun emptyComposeIsNoOp() {
        val m = composeMiddleware<MwS>(emptyList())
        m(MwBump(), MwS(), MwS(v = 1))
    }

    fun singleMiddlewareReturnedVerbatim() {
        val m: Middleware<MwS> = { _, _, _ -> }
        assertEquals(m, composeMiddleware(listOf(m)))
    }

    fun runsInOrder() {
        val calls = mutableListOf<String>()
        val composed = composeMiddleware<MwS>(listOf(
            { _, _, _ -> calls.add("a") },
            { _, _, _ -> calls.add("b") },
            { _, _, _ -> calls.add("c") },
        ))
        composed(MwBump(), MwS(), MwS(v = 1))
        assertEquals(listOf("a", "b", "c"), calls)
    }

    fun isolatesThrows() {
        val calls = mutableListOf<String>()
        val composed = composeMiddleware<MwS>(listOf(
            { _, _, _ -> calls.add("a") },
            { _, _, _ -> throw RuntimeException("boom") },
            { _, _, _ -> calls.add("c") },
        ))
        composed(MwBump(), MwS(), MwS(v = 1))
        assertEquals(listOf("a", "c"), calls)
    }

    fun loggerMiddlewareDoesNotThrow() {
        val m = loggerMiddleware<MwS>()
        m(MwBump(), MwS(), MwS(v = 1))
    }
}

/** Registers every case of [MiddlewareTest] on test-bootstrap's L0 suite (one fresh instance per case). */
fun registerMiddlewareTest(suite: Suite) {
    suite.add("mosaic-flux-compose/emptyComposeIsNoOp") {
        MiddlewareTest().emptyComposeIsNoOp()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/singleMiddlewareReturnedVerbatim") {
        MiddlewareTest().singleMiddlewareReturnedVerbatim()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/runsInOrder") {
        MiddlewareTest().runsInOrder()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/isolatesThrows") {
        MiddlewareTest().isolatesThrows()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/loggerMiddlewareDoesNotThrow") {
        MiddlewareTest().loggerMiddlewareDoesNotThrow()
        Verdict.Pass
    }
}
