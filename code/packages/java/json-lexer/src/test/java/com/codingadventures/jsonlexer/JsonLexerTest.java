package com.codingadventures.jsonlexer;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.lexer.LexerError;
import com.codingadventures.lexer.Token;
import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.ArrayList;
import java.util.List;

/** Tests for {@link JsonLexer}, run through the zero-dependency test-bootstrap harness. */
public final class JsonLexerTest {

    private JsonLexerTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "pingReturnsPackageName", JsonLexerTest::pingReturnsPackageName);
        add(suite, "structuralTokens", JsonLexerTest::structuralTokens);
        add(suite, "valueTokens", JsonLexerTest::valueTokens);
        add(suite, "stringTokenKeepsQuotesAndEscapes", JsonLexerTest::stringTokenKeepsQuotesAndEscapes);
        add(suite, "whitespaceIsSkipped", JsonLexerTest::whitespaceIsSkipped);
        add(suite, "emptyInputIsJustEof", JsonLexerTest::emptyInputIsJustEof);
        add(suite, "unexpectedCharacterFails", JsonLexerTest::unexpectedCharacterFails);
        add(suite, "grammarAccessorsWork", JsonLexerTest::grammarAccessorsWork);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Runnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            }
        });
    }

    private static List<String> types(String source) throws LexerError {
        List<String> out = new ArrayList<>();
        for (Token t : JsonLexer.tokenize(source)) {
            out.add(t.effectiveTypeName());
        }
        return out;
    }

    static void pingReturnsPackageName() {
        expect(new JsonLexer().ping()).toBe("json-lexer");
    }

    static void structuralTokens() {
        try {
            expect(types("{}[]:,")).toBe(
                    List.of("LBRACE", "RBRACE", "LBRACKET", "RBRACKET", "COLON", "COMMA", "EOF"));
        } catch (LexerError e) {
            throw new AssertionError(e);
        }
    }

    static void valueTokens() {
        try {
            expect(types("true false null 12 \"s\"")).toBe(
                    List.of("TRUE", "FALSE", "NULL", "NUMBER", "STRING", "EOF"));
        } catch (LexerError e) {
            throw new AssertionError(e);
        }
    }

    static void stringTokenKeepsQuotesAndEscapes() {
        try {
            List<Token> tokens = JsonLexer.tokenize("\"a\\nb\"");
            expect(tokens.get(0).getValue()).toBe("\"a\\nb\"");
        } catch (LexerError e) {
            throw new AssertionError(e);
        }
    }

    static void whitespaceIsSkipped() {
        try {
            List<Token> tokens = JsonLexer.tokenize(" \t\r\n[ 1 ,\n 2 ] ");
            expect(tokens.size()).toBe(6);
            expect(tokens.get(1).getValue()).toBe("1");
            expect(tokens.get(1).getLine()).toBe(2);
        } catch (LexerError e) {
            throw new AssertionError(e);
        }
    }

    static void emptyInputIsJustEof() {
        try {
            expect(types("")).toBe(List.of("EOF"));
        } catch (LexerError e) {
            throw new AssertionError(e);
        }
    }

    static void unexpectedCharacterFails() {
        boolean threw = false;
        try {
            JsonLexer.tokenize("[1, @]");
        } catch (LexerError e) {
            threw = true;
            expect(e.getLine()).toBe(1);
        }
        expect(threw).toBeTrue();
    }

    static void grammarAccessorsWork() {
        expect(JsonLexer.tokenGrammar().getDefinitions().size()).toBe(11);
        expect(JsonLexer.createLexer()).toBeNotNull();
    }
}
