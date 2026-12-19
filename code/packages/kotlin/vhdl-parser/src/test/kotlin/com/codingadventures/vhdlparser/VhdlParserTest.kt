// Test suite for vhdl-parser.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `./gradlew test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.vhdlparser

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("vhdl-parser/parsesSimpleEntity") {
        val ast = VhdlParser.parseVhdl("entity top is end entity top;")

        expect(ast.ruleName).toBe("design_file")
        expect(ast.descendantCount() > 0).toBeTrue()
        Verdict.Pass
    }

    suite.add("vhdl-parser/defaultVersionMatchesExplicit2008") {
        val defaultAst = VhdlParser.parseVhdl("entity top is end entity top;")
        val explicitAst = VhdlParser.parseVhdl("entity top is end entity top;", "2008")

        expect(explicitAst.ruleName).toBe(defaultAst.ruleName)
        Verdict.Pass
    }

    suite.add("vhdl-parser/rejectsUnknownVersion") {
        var error: IllegalArgumentException? = null
        try {
            VhdlParser.parseVhdl("entity top is end entity top;", "2099")
            throw AssertionError("expected IllegalArgumentException to be thrown")
        } catch (e: IllegalArgumentException) {
            error = e
        }

        expect(error!!.message!!.contains("Unknown VHDL version")).toBeTrue()
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
