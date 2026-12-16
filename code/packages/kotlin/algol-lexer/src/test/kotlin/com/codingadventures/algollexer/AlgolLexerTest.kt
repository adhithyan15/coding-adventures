// Test suite for algol-lexer.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `./gradlew test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.algollexer

import com.codingadventures.lexer.TokenType
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("algol-lexer/tokenizesAssignmentStatement") {
        val tokens = AlgolLexer.tokenizeAlgol("begin integer x; x := 42 end")

        expect(tokens[0].type).toBe(TokenType.KEYWORD)
        expect(tokens[0].value).toBe("begin")
        expect(tokens[1].type).toBe(TokenType.KEYWORD)
        expect(tokens[1].value).toBe("integer")
        expect(tokens[2].effectiveTypeName()).toBe("NAME")
        expect(tokens[2].value).toBe("x")
        expect(tokens[4].effectiveTypeName()).toBe("NAME")
        expect(tokens[4].value).toBe("x")
        expect(tokens[5].effectiveTypeName()).toBe("ASSIGN")
        expect(tokens[5].value).toBe(":=")
        expect(tokens[6].effectiveTypeName()).toBe("INTEGER_LIT")
        expect(tokens[6].value).toBe("42")
        Verdict.Pass
    }

    suite.add("algol-lexer/defaultVersionMatchesExplicitAlgol60") {
        val defaultTokens = AlgolLexer.tokenizeAlgol("begin integer x; x := 42 end")
        val explicitTokens = AlgolLexer.tokenizeAlgol("begin integer x; x := 42 end", "algol60")

        expect(explicitTokens).toBe(defaultTokens)
        Verdict.Pass
    }

    suite.add("algol-lexer/rejectsUnknownVersion") {
        var error: IllegalArgumentException? = null
        try {
            AlgolLexer.tokenizeAlgol("begin integer x; x := 42 end", "algol68")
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
