package org.mosaic.flux

import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict


private data class StS(val count: Int = 0, val label: String = "")

private class StIncrement : MosaicAction<StS> {
    override fun apply(state: StS): StS = state.copy(count = state.count + 1)
}

private data class StSetLabel(val label: String) : MosaicAction<StS> {
    override fun apply(state: StS): StS = state.copy(label = label)
}

private class StNoOp : MosaicAction<StS> {
    override fun apply(state: StS): StS = state
}

class StoreTest {
    fun startsAtInitialState() {
        val store = MosaicStore(StS())
        assertEquals(StS(), store.state)
    }

    fun dispatchAppliesAction() {
        val store = MosaicStore(StS())
        store.dispatch(StIncrement())
        assertEquals(1, store.state.count)
    }

    fun payloadedActionWorks() {
        val store = MosaicStore(StS())
        store.dispatch(StSetLabel("hi"))
        assertEquals("hi", store.state.label)
    }

    fun selectReturnsProjection() {
        val store = MosaicStore(StS(count = 5))
        assertEquals(5, store.select { it.count })
    }

    fun subscribeFiresOnChangedSlice() {
        val store = MosaicStore(StS())
        val received = mutableListOf<Int>()
        store.subscribe({ it.count }, { a, b -> a == b }) { received.add(it) }
        store.dispatch(StIncrement())
        assertEquals(listOf(1), received)
    }

    fun subscribeDoesNotFireOnUnrelatedChange() {
        val store = MosaicStore(StS())
        val received = mutableListOf<Int>()
        store.subscribe({ it.count }, { a, b -> a == b }) { received.add(it) }
        store.dispatch(StSetLabel("ignore"))
        assertTrue(received.isEmpty())
    }

    fun unsubscribeStopsNotifications() {
        val store = MosaicStore(StS())
        val received = mutableListOf<Int>()
        val unsub = store.subscribe({ it.count }, { a, b -> a == b }) { received.add(it) }
        store.dispatch(StIncrement())
        unsub()
        store.dispatch(StIncrement())
        assertEquals(listOf(1), received)
    }

    fun middlewareSeesTriple() {
        val seen = mutableListOf<Triple<String, Int, Int>>()
        val m: Middleware<StS> = { action, prev, next ->
            seen.add(Triple(action::class.simpleName ?: "?", prev.count, next.count))
        }
        val store = MosaicStore(StS(), listOf(m))
        store.dispatch(StIncrement())
        assertEquals(1, seen.size)
        assertEquals(0, seen[0].second)
        assertEquals(1, seen[0].third)
    }

    fun noOpDispatchSkipsSubscriberButRunsMiddleware() {
        var subscriberCalls = 0
        var middlewareCalls = 0
        val store = MosaicStore(
            StS(),
            listOf({ _, _, _ -> middlewareCalls++ }),
        )
        store.subscribe({ it.count }, { a, b -> a == b }) { subscriberCalls++ }
        store.dispatch(StNoOp())
        assertEquals(0, subscriberCalls)
        assertEquals(1, middlewareCalls)
    }

    fun stateFlowExposesCurrentState() {
        val store = MosaicStore(StS(count = 42))
        assertEquals(42, store.stateFlow.value.count)
        store.dispatch(StIncrement())
        assertEquals(43, store.stateFlow.value.count)
    }

    fun customEqualityRespected() {
        val store = MosaicStore(StS())
        val received = mutableListOf<Int>()
        store.subscribe({ it.count }, { _, _ -> true }) { received.add(it) }
        store.dispatch(StIncrement())
        assertTrue(received.isEmpty())
    }
}

/** Registers every case of [StoreTest] on test-bootstrap's L0 suite (one fresh instance per case). */
fun registerStoreTest(suite: Suite) {
    suite.add("mosaic-flux-compose/startsAtInitialState") {
        StoreTest().startsAtInitialState()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/dispatchAppliesAction") {
        StoreTest().dispatchAppliesAction()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/payloadedActionWorks") {
        StoreTest().payloadedActionWorks()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/selectReturnsProjection") {
        StoreTest().selectReturnsProjection()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/subscribeFiresOnChangedSlice") {
        StoreTest().subscribeFiresOnChangedSlice()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/subscribeDoesNotFireOnUnrelatedChange") {
        StoreTest().subscribeDoesNotFireOnUnrelatedChange()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/unsubscribeStopsNotifications") {
        StoreTest().unsubscribeStopsNotifications()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/middlewareSeesTriple") {
        StoreTest().middlewareSeesTriple()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/noOpDispatchSkipsSubscriberButRunsMiddleware") {
        StoreTest().noOpDispatchSkipsSubscriberButRunsMiddleware()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/stateFlowExposesCurrentState") {
        StoreTest().stateFlowExposesCurrentState()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/customEqualityRespected") {
        StoreTest().customEqualityRespected()
        Verdict.Pass
    }
}
