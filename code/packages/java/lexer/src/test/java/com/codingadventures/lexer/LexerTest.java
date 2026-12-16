package com.codingadventures.lexer;

// This suite runs on test-bootstrap's L0 runner (TAP output), not JUnit.

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.grammartools.TokenGrammar;
import com.codingadventures.grammartools.TokenGrammarError;
import com.codingadventures.grammartools.TokenGrammarParser;
import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;

public final class LexerTest {

    private LexerTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    private static void add(Suite suite, String id, Body body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Exception e) {
                return Verdict.fail(FailureIds.PANIC, e.toString());
            }
        });
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "construction", LexerTest::construction);
        add(suite, "effectiveTypeNameWithoutTypeName", LexerTest::effectiveTypeNameWithoutTypeName);
        add(suite, "effectiveTypeNameWithTypeName", LexerTest::effectiveTypeNameWithTypeName);
        add(suite, "flagPrecededByNewline", LexerTest::flagPrecededByNewline);
        add(suite, "flagContextKeyword", LexerTest::flagContextKeyword);
        add(suite, "toStringFormat", LexerTest::toStringFormat);
        add(suite, "equality", LexerTest::equality);
        add(suite, "inequality", LexerTest::inequality);
        add(suite, "simpleTokenization", LexerTest::simpleTokenization);
        add(suite, "lineAndColumnTracking", LexerTest::lineAndColumnTracking);
        add(suite, "keywordPromotion", LexerTest::keywordPromotion);
        add(suite, "aliasedToken", LexerTest::aliasedToken);
        add(suite, "unexpectedCharacterError", LexerTest::unexpectedCharacterError);
        add(suite, "reservedKeywordError", LexerTest::reservedKeywordError);
        add(suite, "emptyInput", LexerTest::emptyInput);
        add(suite, "multiplePatterns", LexerTest::multiplePatterns);
        add(suite, "firstMatchWins", LexerTest::firstMatchWins);
        add(suite, "contextKeywordFlag", LexerTest::contextKeywordFlag);
        add(suite, "errorRecoveryPatterns", LexerTest::errorRecoveryPatterns);
        add(suite, "precededByNewlineFlag", LexerTest::precededByNewlineFlag);
        System.exit(L0Runner.runMain(suite, args));
    }


    // =========================================================================
    // Token Tests
    // =========================================================================

    static void construction() {
        Token t = new Token(TokenType.NUMBER, "42", 1, 1);
        expect(t.getType()).toBe(TokenType.NUMBER);
        expect(t.getValue()).toBe("42");
        expect(t.getLine()).toBe(1);
        expect(t.getColumn()).toBe(1);
    }

    static void effectiveTypeNameWithoutTypeName() {
        Token t = new Token(TokenType.NUMBER, "42", 1, 1);
        expect(t.effectiveTypeName()).toBe("NUMBER");
    }

    static void effectiveTypeNameWithTypeName() {
        Token t = new Token(TokenType.GRAMMAR, "42", 1, 1, "INT");
        expect(t.effectiveTypeName()).toBe("INT");
    }

    static void flagPrecededByNewline() {
        Token t = new Token(TokenType.GRAMMAR, "x", 2, 1, "NAME", Token.FLAG_PRECEDED_BY_NEWLINE);
        expect(t.hasFlag(Token.FLAG_PRECEDED_BY_NEWLINE)).toBeTrue();
        expect(t.hasFlag(Token.FLAG_CONTEXT_KEYWORD)).toBeFalse();
    }

    static void flagContextKeyword() {
        Token t = new Token(TokenType.GRAMMAR, "async", 1, 1, "NAME", Token.FLAG_CONTEXT_KEYWORD);
        expect(t.hasFlag(Token.FLAG_CONTEXT_KEYWORD)).toBeTrue();
    }

    static void toStringFormat() {
        Token t = new Token(TokenType.NUMBER, "42", 1, 5);
        expect(t.toString()).toBe("Token(NUMBER, \"42\", 1:5)");
    }

    static void equality() {
        Token a = new Token(TokenType.NUMBER, "42", 1, 1);
        Token b = new Token(TokenType.NUMBER, "42", 1, 1);
        expect(b).toBe(a);
    }

    static void inequality() {
        Token a = new Token(TokenType.NUMBER, "42", 1, 1);
        Token b = new Token(TokenType.NUMBER, "43", 1, 1);
        expect(b).not().toBe(a);
    }

    // =========================================================================
    // Grammar Lexer Tests
    // =========================================================================

    private static TokenGrammar parseGrammar(String source) {
        try {
            return TokenGrammarParser.parse(source);
        } catch (TokenGrammarError e) {
            throw new RuntimeException(e);
        }
    }

    static void simpleTokenization() throws Exception {
        TokenGrammar g = parseGrammar(
                "NUMBER = /[0-9]+/\nPLUS = \"+\"\nskip:\n  WS = /[ \\t]+/\n");
        GrammarLexer lexer = new GrammarLexer(g);
        List<Token> tokens = lexer.tokenize("42 + 7");

        expect(tokens.size()).toBe(4); // NUMBER, PLUS, NUMBER, EOF
        expect(tokens.get(0).getTypeName()).toBe("NUMBER");
        expect(tokens.get(0).getValue()).toBe("42");
        expect(tokens.get(1).getTypeName()).toBe("PLUS");
        expect(tokens.get(2).getTypeName()).toBe("NUMBER");
        expect(tokens.get(2).getValue()).toBe("7");
        expect(tokens.get(3).getTypeName()).toBe("EOF");
    }

    static void lineAndColumnTracking() throws Exception {
        TokenGrammar g = parseGrammar(
                "NAME = /[a-z]+/\nNL = /\\n/\nskip:\n  WS = /[ \\t]+/\n");
        GrammarLexer lexer = new GrammarLexer(g);
        List<Token> tokens = lexer.tokenize("abc\ndef");

        expect(tokens.get(0).getValue()).toBe("abc");
        expect(tokens.get(0).getLine()).toBe(1);
        expect(tokens.get(0).getColumn()).toBe(1);

        // NL token
        expect(tokens.get(1).getLine()).toBe(1);
        expect(tokens.get(1).getColumn()).toBe(4);

        expect(tokens.get(2).getValue()).toBe("def");
        expect(tokens.get(2).getLine()).toBe(2);
        expect(tokens.get(2).getColumn()).toBe(1);
    }

    static void keywordPromotion() throws Exception {
        TokenGrammar g = parseGrammar(
                "NAME = /[a-z]+/\nskip:\n  WS = /[ \\t]+/\nkeywords:\n  if\n  else\n");
        GrammarLexer lexer = new GrammarLexer(g);
        List<Token> tokens = lexer.tokenize("if x else y");

        expect(tokens.get(0).getTypeName()).toBe("KEYWORD");
        expect(tokens.get(0).getValue()).toBe("if");
        expect(tokens.get(1).getTypeName()).toBe("NAME");
        expect(tokens.get(2).getTypeName()).toBe("KEYWORD");
        expect(tokens.get(3).getTypeName()).toBe("NAME");
    }

    static void aliasedToken() throws Exception {
        TokenGrammar g = parseGrammar(
                "STRING_DQ = /\"[^\"]*\"/ -> STRING\nskip:\n  WS = /[ \\t]+/\n");
        GrammarLexer lexer = new GrammarLexer(g);
        List<Token> tokens = lexer.tokenize("\"hello\"");

        expect(tokens.get(0).getTypeName()).toBe("STRING");
        expect(tokens.get(0).getValue()).toBe("\"hello\"");
    }

    static void unexpectedCharacterError() {
        TokenGrammar g = parseGrammar("NUMBER = /[0-9]+/\n");
        GrammarLexer lexer = new GrammarLexer(g);
        expectThrown(() -> lexer.tokenize("abc")).toThrow(LexerError.class);
    }

    static void reservedKeywordError() {
        TokenGrammar g = parseGrammar(
                "NAME = /[a-z]+/\nreserved:\n  class\n");
        GrammarLexer lexer = new GrammarLexer(g);
        expectThrown(() -> lexer.tokenize("class")).toThrow(LexerError.class);
    }

    static void emptyInput() throws Exception {
        TokenGrammar g = parseGrammar("NUMBER = /[0-9]+/\n");
        GrammarLexer lexer = new GrammarLexer(g);
        List<Token> tokens = lexer.tokenize("");
        expect(tokens.size()).toBe(1);
        expect(tokens.get(0).getTypeName()).toBe("EOF");
    }

    static void multiplePatterns() throws Exception {
        TokenGrammar g = parseGrammar(
                "NUMBER = /[0-9]+/\nNAME = /[a-zA-Z_][a-zA-Z0-9_]*/\nPLUS = \"+\"\nMINUS = \"-\"\n"
                + "skip:\n  WS = /[ \\t]+/\n");
        GrammarLexer lexer = new GrammarLexer(g);
        List<Token> tokens = lexer.tokenize("x + 42 - y");
        expect(tokens.size()).toBe(6); // NAME PLUS NUMBER MINUS NAME EOF
    }

    static void firstMatchWins() throws Exception {
        // When two patterns could match at the same position, the first
        // definition in the file wins. Here FLOAT is listed before INT,
        // so "3.14" matches FLOAT rather than INT + error.
        TokenGrammar g = parseGrammar(
                "FLOAT = /[0-9]+\\.[0-9]+/\nINT = /[0-9]+/\nskip:\n  WS = /[ \\t]+/\n");
        GrammarLexer lexer = new GrammarLexer(g);
        List<Token> tokens = lexer.tokenize("3.14 42");
        expect(tokens.get(0).getTypeName()).toBe("FLOAT");
        expect(tokens.get(0).getValue()).toBe("3.14");
        expect(tokens.get(1).getTypeName()).toBe("INT");
        expect(tokens.get(1).getValue()).toBe("42");
    }

    static void contextKeywordFlag() throws Exception {
        TokenGrammar g = parseGrammar(
                "NAME = /[a-z]+/\nskip:\n  WS = /[ \\t]+/\ncontext_keywords:\n  async\n");
        GrammarLexer lexer = new GrammarLexer(g);
        List<Token> tokens = lexer.tokenize("async foo");
        expect(tokens.get(0).hasFlag(Token.FLAG_CONTEXT_KEYWORD)).toBeTrue();
        expect(tokens.get(1).hasFlag(Token.FLAG_CONTEXT_KEYWORD)).toBeFalse();
    }

    static void errorRecoveryPatterns() throws Exception {
        TokenGrammar g = parseGrammar(
                "STRING = /\"[^\"]*\"/\nskip:\n  WS = /[ \\t]+/\nerrors:\n  BAD_STRING = /\"[^\"\\n]*/\n");
        GrammarLexer lexer = new GrammarLexer(g);
        List<Token> tokens = lexer.tokenize("\"unclosed");
        expect(tokens.get(0).getTypeName()).toBe("BAD_STRING");
    }

    static void precededByNewlineFlag() throws Exception {
        TokenGrammar g = parseGrammar(
                "NAME = /[a-z]+/\nskip:\n  WS = /[ \\t\\n]+/\n");
        GrammarLexer lexer = new GrammarLexer(g);
        List<Token> tokens = lexer.tokenize("a\nb");
        expect(tokens.get(0).hasFlag(Token.FLAG_PRECEDED_BY_NEWLINE)).toBeFalse();
        expect(tokens.get(1).hasFlag(Token.FLAG_PRECEDED_BY_NEWLINE)).toBeTrue();
    }
}
