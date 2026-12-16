package org.mosaic.flux

import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict


private data class ActionTestS(val count: Int = 0)

private class ActionTestInc : MosaicAction<ActionTestS> {
    override fun apply(state: ActionTestS): ActionTestS = state.copy(count = state.count + 1)
}

private data class ActionTestAdd(val amount: Int) : MosaicAction<ActionTestS> {
    override fun apply(state: ActionTestS): ActionTestS = state.copy(count = state.count + amount)
}

class ActionTest {
    fun applyReturnsNextStateWithoutMutatingInput() {
        val initial = ActionTestS(count = 5)
        val next = ActionTestInc().apply(initial)
        assertEquals(6, next.count)
        assertEquals(5, initial.count)  // Kotlin data class copy semantics
    }

    fun payloadAccessible() {
        val action = ActionTestAdd(amount = 7)
        assertEquals(7, action.amount)
        assertEquals(10, action.apply(ActionTestS(count = 3)).count)
    }

    fun deterministic() {
        val state = ActionTestS(count = 0)
        val action = ActionTestAdd(amount = 5)
        assertEquals(action.apply(state), action.apply(state))
    }
}

/** Registers every case of [ActionTest] on test-bootstrap's L0 suite (one fresh instance per case). */
fun registerActionTest(suite: Suite) {
    suite.add("mosaic-flux-compose/applyReturnsNextStateWithoutMutatingInput") {
        ActionTest().applyReturnsNextStateWithoutMutatingInput()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/payloadAccessible") {
        ActionTest().payloadAccessible()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/deterministic") {
        ActionTest().deterministic()
        Verdict.Pass
    }
}
