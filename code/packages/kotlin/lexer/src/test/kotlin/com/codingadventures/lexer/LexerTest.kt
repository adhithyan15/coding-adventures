package com.codingadventures.lexer

// This suite runs on test-bootstrap's L0 runner (TAP output), not kotlin.test/JUnit.

import com.codingadventures.grammartools.parseTokenGrammar
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.system.exitProcess

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("lexer/tokenConstruction") {
        val t = Token(TokenType.NUMBER, "42", 1, 1)
        expect(t.type).toBe(TokenType.NUMBER)
        expect(t.value).toBe("42")
        Verdict.Pass
    }

    suite.add("lexer/effectiveTypeName") {
        expect(Token(TokenType.NUMBER, "42", 1, 1).effectiveTypeName()).toBe("NUMBER")
        expect(Token(TokenType.GRAMMAR, "42", 1, 1, "INT").effectiveTypeName()).toBe("INT")
        Verdict.Pass
    }

    suite.add("lexer/flags") {
        val t = Token(TokenType.GRAMMAR, "x", 1, 1, "NAME", FLAG_PRECEDED_BY_NEWLINE)
        expect(t.hasFlag(FLAG_PRECEDED_BY_NEWLINE)).toBeTrue()
        expect(t.hasFlag(FLAG_CONTEXT_KEYWORD)).toBeFalse()
        Verdict.Pass
    }

    suite.add("lexer/simpleTokenization") {
        val g = parseTokenGrammar("NUMBER = /[0-9]+/\nPLUS = \"+\"\nskip:\n  WS = /[ \\t]+/\n")
        val tokens = GrammarLexer(g).tokenize("42 + 7")
        expect(tokens.size).toBe(4)
        expect(tokens[0].typeName).toBe("NUMBER")
        expect(tokens[0].value).toBe("42")
        expect(tokens[1].typeName).toBe("PLUS")
        expect(tokens[2].typeName).toBe("NUMBER")
        expect(tokens[3].typeName).toBe("EOF")
        Verdict.Pass
    }

    suite.add("lexer/lineColumnTracking") {
        val g = parseTokenGrammar("NAME = /[a-z]+/\nNL = /\\n/\nskip:\n  WS = /[ \\t]+/\n")
        val tokens = GrammarLexer(g).tokenize("abc\ndef")
        expect(tokens[0].line).toBe(1)
        expect(tokens[0].column).toBe(1)
        expect(tokens[2].line).toBe(2)
        expect(tokens[2].column).toBe(1)
        Verdict.Pass
    }

    suite.add("lexer/keywordPromotion") {
        val g = parseTokenGrammar("NAME = /[a-z]+/\nskip:\n  WS = /[ \\t]+/\nkeywords:\n  if\n  else\n")
        val tokens = GrammarLexer(g).tokenize("if x else y")
        expect(tokens[0].typeName).toBe("KEYWORD")
        expect(tokens[1].typeName).toBe("NAME")
        expect(tokens[2].typeName).toBe("KEYWORD")
        Verdict.Pass
    }

    suite.add("lexer/aliasedToken") {
        val g = parseTokenGrammar("STRING_DQ = /\"[^\"]*\"/ -> STRING\n")
        val tokens = GrammarLexer(g).tokenize("\"hello\"")
        expect(tokens[0].typeName).toBe("STRING")
        Verdict.Pass
    }

    suite.add("lexer/unexpectedCharacter") {
        val g = parseTokenGrammar("NUMBER = /[0-9]+/\n")
        expectThrown { GrammarLexer(g).tokenize("abc") }.toThrow(LexerError::class.java)
        Verdict.Pass
    }

    suite.add("lexer/reservedKeyword") {
        val g = parseTokenGrammar("NAME = /[a-z]+/\nreserved:\n  class\n")
        expectThrown { GrammarLexer(g).tokenize("class") }.toThrow(LexerError::class.java)
        Verdict.Pass
    }

    suite.add("lexer/emptyInput") {
        val g = parseTokenGrammar("NUMBER = /[0-9]+/\n")
        val tokens = GrammarLexer(g).tokenize("")
        expect(tokens.size).toBe(1)
        expect(tokens[0].typeName).toBe("EOF")
        Verdict.Pass
    }

    suite.add("lexer/contextKeywordFlag") {
        val g = parseTokenGrammar("NAME = /[a-z]+/\nskip:\n  WS = /[ \\t]+/\ncontext_keywords:\n  async\n")
        val tokens = GrammarLexer(g).tokenize("async foo")
        expect(tokens[0].hasFlag(FLAG_CONTEXT_KEYWORD)).toBeTrue()
        expect(tokens[1].hasFlag(FLAG_CONTEXT_KEYWORD)).toBeFalse()
        Verdict.Pass
    }

    suite.add("lexer/errorRecovery") {
        val g = parseTokenGrammar("STRING = /\"[^\"]*\"/\nskip:\n  WS = /[ \\t]+/\nerrors:\n  BAD_STRING = /\"[^\"\\n]*/\n")
        val tokens = GrammarLexer(g).tokenize("\"unclosed")
        expect(tokens[0].typeName).toBe("BAD_STRING")
        Verdict.Pass
    }

    suite.add("lexer/precededByNewlineFlag") {
        val g = parseTokenGrammar("NAME = /[a-z]+/\nskip:\n  WS = /[ \\t\\n]+/\n")
        val tokens = GrammarLexer(g).tokenize("a\nb")
        expect(tokens[0].hasFlag(FLAG_PRECEDED_BY_NEWLINE)).toBeFalse()
        expect(tokens[1].hasFlag(FLAG_PRECEDED_BY_NEWLINE)).toBeTrue()
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
