// Test suite for verilog-parser.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `./gradlew test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.verilogparser

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("verilog-parser/parsesSimpleModule") {
        val ast = VerilogParser.parseVerilog("module top; endmodule")

        expect(ast.ruleName).toBe("source_text")
        expect(ast.descendantCount() > 0).toBeTrue()
        Verdict.Pass
    }

    suite.add("verilog-parser/defaultVersionMatchesExplicit2005") {
        val defaultAst = VerilogParser.parseVerilog("module top; endmodule")
        val explicitAst = VerilogParser.parseVerilog("module top; endmodule", "2005")

        expect(explicitAst.ruleName).toBe(defaultAst.ruleName)
        Verdict.Pass
    }

    suite.add("verilog-parser/rejectsUnknownVersion") {
        var error: IllegalArgumentException? = null
        try {
            VerilogParser.parseVerilog("module top; endmodule", "2099")
            throw AssertionError("expected IllegalArgumentException to be thrown")
        } catch (e: IllegalArgumentException) {
            error = e
        }

        expect(error!!.message!!.contains("Unknown Verilog version")).toBeTrue()
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
