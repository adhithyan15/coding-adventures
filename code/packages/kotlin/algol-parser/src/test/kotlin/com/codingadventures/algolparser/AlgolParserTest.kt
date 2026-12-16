// Test suite for algol-parser.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `./gradlew test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.algolparser

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("algol-parser/parsesMinimalProgram") {
        val ast = AlgolParser.parseAlgol("begin integer x; x := 42 end")

        expect(ast.ruleName).toBe("program")
        expect(ast.descendantCount() > 0).toBeTrue()
        Verdict.Pass
    }

    suite.add("algol-parser/defaultVersionMatchesExplicitAlgol60") {
        val defaultAst = AlgolParser.parseAlgol("begin integer x; x := 42 end")
        val explicitAst = AlgolParser.parseAlgol("begin integer x; x := 42 end", "algol60")

        expect(explicitAst.ruleName).toBe(defaultAst.ruleName)
        Verdict.Pass
    }

    suite.add("algol-parser/rejectsUnknownVersion") {
        var error: IllegalArgumentException? = null
        try {
            AlgolParser.parseAlgol("begin integer x; x := 42 end", "algol68")
            throw AssertionError("expected IllegalArgumentException to be thrown")
        } catch (e: IllegalArgumentException) {
            error = e
        }

        expect(error!!.message!!.contains("Unknown ALGOL version")).toBeTrue()
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
