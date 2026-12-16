package com.codingadventures.parser

// This suite runs on test-bootstrap's L0 runner (TAP output), not kotlin.test/JUnit.

import com.codingadventures.grammartools.*
import com.codingadventures.lexer.Token
import com.codingadventures.lexer.TokenType
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

private fun makeTokens(vararg typesAndValues: String): List<Token> {
    val tokens = mutableListOf<Token>()
    var i = 0
    while (i < typesAndValues.size) {
        tokens.add(Token(TokenType.GRAMMAR, typesAndValues[i + 1], 1, tokens.size + 1, typesAndValues[i]))
        i += 2
    }
    tokens.add(Token(TokenType.EOF, "", 1, tokens.size + 1, "EOF"))
    return tokens
}

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("parser/emptyNode") {
        val node = ASTNode("test", emptyList())
        expect(node.isLeaf).toBeFalse()
        expect(node.token).toBeNull()
        Verdict.Pass
    }

    suite.add("parser/leafNode") {
        val t = Token(TokenType.NUMBER, "42", 1, 1)
        val node = ASTNode("num", listOf(t))
        expect(node.isLeaf).toBeTrue()
        expect(node.token).toBe(t)
        Verdict.Pass
    }

    suite.add("parser/singleTokenRule") {
        val g = parseParserGrammar("program = NUMBER ;")
        val ast = GrammarParser(g).parse(makeTokens("NUMBER", "42"))
        expect(ast.ruleName).toBe("program")
        Verdict.Pass
    }

    suite.add("parser/sequenceRule") {
        val g = parseParserGrammar("assign = NAME EQUALS NUMBER ;")
        val ast = GrammarParser(g).parse(makeTokens("NAME", "x", "EQUALS", "=", "NUMBER", "42"))
        expect(ast.ruleName).toBe("assign")
        Verdict.Pass
    }

    suite.add("parser/alternationRule") {
        val g = parseParserGrammar("value = NUMBER | NAME ;")
        expect(GrammarParser(g).parse(makeTokens("NUMBER", "42")).ruleName).toBe("value")
        expect(GrammarParser(g).parse(makeTokens("NAME", "x")).ruleName).toBe("value")
        Verdict.Pass
    }

    suite.add("parser/repetitionRule") {
        val g = parseParserGrammar("list = { NUMBER } ;")
        expect(GrammarParser(g).parse(makeTokens()).ruleName).toBe("list")
        expect(GrammarParser(g).parse(makeTokens("NUMBER", "1", "NUMBER", "2")).ruleName).toBe("list")
        Verdict.Pass
    }

    suite.add("parser/optionalRule") {
        val g = parseParserGrammar("maybe = [ NUMBER ] ;")
        expect(GrammarParser(g).parse(makeTokens("NUMBER", "42")).ruleName).toBe("maybe")
        expect(GrammarParser(g).parse(makeTokens()).ruleName).toBe("maybe")
        Verdict.Pass
    }

    suite.add("parser/nestedRules") {
        val g = parseParserGrammar("program = { statement } ;\nstatement = NUMBER ;")
        expect(GrammarParser(g).parse(makeTokens("NUMBER", "1", "NUMBER", "2")).ruleName).toBe("program")
        Verdict.Pass
    }

    suite.add("parser/parseFailure") {
        val g = parseParserGrammar("program = NUMBER ;")
        expectThrown { GrammarParser(g).parse(makeTokens("NAME", "x")) }.toThrow(GrammarParseError::class.java)
        Verdict.Pass
    }

    suite.add("parser/emptyGrammar") {
        val g = ParserGrammar()
        expectThrown { GrammarParser(g).parse(makeTokens()) }.toThrow(GrammarParseError::class.java)
        Verdict.Pass
    }

    suite.add("parser/positiveLookahead") {
        val g = parseParserGrammar("check = &NUMBER NUMBER ;")
        expect(GrammarParser(g).parse(makeTokens("NUMBER", "42")).ruleName).toBe("check")
        Verdict.Pass
    }

    suite.add("parser/negativeLookahead") {
        val g = parseParserGrammar("check = !NAME NUMBER ;")
        expect(GrammarParser(g).parse(makeTokens("NUMBER", "42")).ruleName).toBe("check")
        Verdict.Pass
    }

    suite.add("parser/negativeLookaheadFails") {
        val g = parseParserGrammar("check = !NUMBER NUMBER ;")
        expectThrown { GrammarParser(g).parse(makeTokens("NUMBER", "42")) }.toThrow(GrammarParseError::class.java)
        Verdict.Pass
    }

    suite.add("parser/separatedRepetition") {
        val g = parseParserGrammar("args = { NUMBER // COMMA } ;")
        expect(GrammarParser(g).parse(makeTokens("NUMBER", "1", "COMMA", ",", "NUMBER", "2")).ruleName).toBe("args")
        Verdict.Pass
    }

    suite.add("parser/literalMatch") {
        val g = parseParserGrammar("op = \"+\" ;")
        expect(GrammarParser(g).parse(makeTokens("PLUS", "+")).ruleName).toBe("op")
        Verdict.Pass
    }

    suite.add("parser/descendantCount") {
        val t = Token(TokenType.NUMBER, "1", 1, 1)
        val leaf = ASTNode("num", listOf(t))
        val parent = ASTNode("expr", listOf(leaf))
        expect(parent.descendantCount()).toBe(2)
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
