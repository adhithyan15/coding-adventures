// Test suite for vhdl-lexer.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `./gradlew test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.vhdllexer

import com.codingadventures.lexer.TokenType
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("vhdl-lexer/normalizesCaseInsensitiveTokens") {
        val tokens = VhdlLexer.tokenizeVhdl("ENTITY TOP IS END ENTITY TOP;")

        expect(tokens[0].type).toBe(TokenType.KEYWORD)
        expect(tokens[0].value).toBe("entity")
        expect(tokens[1].effectiveTypeName()).toBe("NAME")
        expect(tokens[1].value).toBe("top")
        Verdict.Pass
    }

    suite.add("vhdl-lexer/defaultVersionMatchesExplicit2008") {
        val defaultTokens = VhdlLexer.tokenizeVhdl("entity top is end entity top;")
        val explicitTokens = VhdlLexer.tokenizeVhdl("entity top is end entity top;", "2008")

        expect(explicitTokens).toBe(defaultTokens)
        Verdict.Pass
    }

    suite.add("vhdl-lexer/rejectsUnknownVersion") {
        var error: IllegalArgumentException? = null
        try {
            VhdlLexer.tokenizeVhdl("entity top is end entity top;", "2099")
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
