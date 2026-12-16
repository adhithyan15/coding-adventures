// Test suite for starlark-parser.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `./gradlew test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.starlarkparser

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("starlark-parser/pingReturnsPackageName") {
        expect(StarlarkParser().ping()).toBe("starlark-parser")
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
