package com.codingadventures.algollexer;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.lexer.Token;
import com.codingadventures.lexer.TokenType;
import java.util.List;

public final class AlgolLexerTest {

    private AlgolLexerTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "tokenizesAssignmentStatement", AlgolLexerTest::tokenizesAssignmentStatement);
        add(suite, "defaultVersionMatchesExplicitAlgol60", AlgolLexerTest::defaultVersionMatchesExplicitAlgol60);
        add(suite, "rejectsUnknownVersion", AlgolLexerTest::rejectsUnknownVersion);
        System.exit(L0Runner.runMain(suite, args));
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

    static void tokenizesAssignmentStatement() throws Exception {
        List<Token> tokens = AlgolLexer.tokenizeAlgol("begin integer x; x := 42 end");

        expect(tokens.get(0).getType()).toBe(TokenType.KEYWORD);
        expect(tokens.get(0).getValue()).toBe("begin");
        expect(tokens.get(1).getType()).toBe(TokenType.KEYWORD);
        expect(tokens.get(1).getValue()).toBe("integer");
        expect(tokens.get(2).effectiveTypeName()).toBe("NAME");
        expect(tokens.get(2).getValue()).toBe("x");
        expect(tokens.get(4).effectiveTypeName()).toBe("NAME");
        expect(tokens.get(4).getValue()).toBe("x");
        expect(tokens.get(5).effectiveTypeName()).toBe("ASSIGN");
        expect(tokens.get(5).getValue()).toBe(":=");
        expect(tokens.get(6).effectiveTypeName()).toBe("INTEGER_LIT");
        expect(tokens.get(6).getValue()).toBe("42");
    }

    static void defaultVersionMatchesExplicitAlgol60() throws Exception {
        List<Token> defaultTokens = AlgolLexer.tokenizeAlgol("begin integer x; x := 42 end");
        List<Token> explicitTokens = AlgolLexer.tokenizeAlgol("begin integer x; x := 42 end", "algol60");

        expect(explicitTokens).toBe(defaultTokens);
    }

    static void rejectsUnknownVersion() throws Exception {
        Runnable tokenize = () -> AlgolLexer.tokenizeAlgol("begin integer x; x := 42 end", "algol68");

        expectThrown(tokenize::run).toThrow(IllegalArgumentException.class);
        expectThrown(tokenize::run).toThrow("Unknown ALGOL version");
    }
}
