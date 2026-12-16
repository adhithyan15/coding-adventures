// Test suite for hash-set.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.hashset

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("hash-set/supportsMembershipAndSetAlgebra") {
        val left = HashSet<String>().add("alpha").add("beta")
        val right = HashSet<String>().add("beta").add("gamma")

        expect(left.contains("alpha")).toBeTrue()
        expect(left.remove("alpha")).toBeTrue()
        expect(left.contains("alpha")).toBeFalse()
        expect(left.union(right).size).toBe(2)
        expect(left.intersection(right).contains("beta")).toBeTrue()
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
