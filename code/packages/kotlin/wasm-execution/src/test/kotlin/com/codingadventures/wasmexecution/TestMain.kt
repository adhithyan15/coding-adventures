package com.codingadventures.wasmexecution

// The suite runs on test-bootstrap's L0 runner (TAP v14); no JUnit or kotlin.test.
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()
    registerWasmExecutionHelpersTest(suite)
    registerWasmExecutionTest(suite)
    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
