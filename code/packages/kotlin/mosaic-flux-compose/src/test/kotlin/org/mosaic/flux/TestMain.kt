package org.mosaic.flux

// The suite runs on test-bootstrap's L0 runner (TAP v14); no JUnit or kotlin.test.
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()
    registerActionTest(suite)
    registerDevToolsTest(suite)
    registerMiddlewareTest(suite)
    registerSelectorTest(suite)
    registerStoreTest(suite)
    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
