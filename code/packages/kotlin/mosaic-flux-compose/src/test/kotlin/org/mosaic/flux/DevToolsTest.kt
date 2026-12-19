package org.mosaic.flux

import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict


private data class DtS(val v: Int = 0)

private class DtBump : MosaicAction<DtS> {
    override fun apply(state: DtS): DtS = state.copy(v = state.v + 1)
}

class DevToolsTest {
    fun callable() {
        val m = devToolsMiddleware<DtS>()
        m(DtBump(), DtS(), DtS(v = 1))
    }

    fun customStoreName() {
        val m = devToolsMiddleware<DtS>("my-grid")
        m(DtBump(), DtS(), DtS(v = 1))
    }

    fun integratesWithStore() {
        var probeRuns = 0
        val store = MosaicStore<DtS>(
            DtS(),
            listOf(devToolsMiddleware(), { _, _, _ -> probeRuns++ }),
        )
        store.dispatch(DtBump())
        store.dispatch(DtBump())
        assertEquals(2, probeRuns)
        assertEquals(2, store.state.v)
    }
}

/** Registers every case of [DevToolsTest] on test-bootstrap's L0 suite (one fresh instance per case). */
fun registerDevToolsTest(suite: Suite) {
    suite.add("mosaic-flux-compose/callable") {
        DevToolsTest().callable()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/customStoreName") {
        DevToolsTest().customStoreName()
        Verdict.Pass
    }
    suite.add("mosaic-flux-compose/integratesWithStore") {
        DevToolsTest().integratesWithStore()
        Verdict.Pass
    }
}
