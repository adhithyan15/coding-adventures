// Test suite for verilog-lexer.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `./gradlew test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.veriloglexer

import com.codingadventures.lexer.TokenType
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("verilog-lexer/tokenizesModuleDeclaration") {
        val tokens = VerilogLexer.tokenizeVerilog("module top; endmodule")

        expect(tokens[0].type).toBe(TokenType.KEYWORD)
        expect(tokens[0].value).toBe("module")
        expect(tokens[1].effectiveTypeName()).toBe("NAME")
        expect(tokens[1].value).toBe("top")
        Verdict.Pass
    }

    suite.add("verilog-lexer/defaultVersionMatchesExplicit2005") {
        val defaultTokens = VerilogLexer.tokenizeVerilog("module top; endmodule")
        val explicitTokens = VerilogLexer.tokenizeVerilog("module top; endmodule", "2005")

        expect(explicitTokens).toBe(defaultTokens)
        Verdict.Pass
    }

    suite.add("verilog-lexer/rejectsUnknownVersion") {
        var error: IllegalArgumentException? = null
        try {
            VerilogLexer.tokenizeVerilog("module top; endmodule", "2099")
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
