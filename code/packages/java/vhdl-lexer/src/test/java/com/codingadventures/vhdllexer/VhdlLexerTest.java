package com.codingadventures.vhdllexer;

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

public final class VhdlLexerTest {

    private VhdlLexerTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "normalizesCaseInsensitiveTokens", VhdlLexerTest::normalizesCaseInsensitiveTokens);
        add(suite, "defaultVersionMatchesExplicit2008", VhdlLexerTest::defaultVersionMatchesExplicit2008);
        add(suite, "rejectsUnknownVersion", VhdlLexerTest::rejectsUnknownVersion);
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

    static void normalizesCaseInsensitiveTokens() throws Exception {
        List<Token> tokens = VhdlLexer.tokenizeVhdl("ENTITY TOP IS END ENTITY TOP;");

        expect(tokens.get(0).getType()).toBe(TokenType.KEYWORD);
        expect(tokens.get(0).getValue()).toBe("entity");
        expect(tokens.get(1).effectiveTypeName()).toBe("NAME");
        expect(tokens.get(1).getValue()).toBe("top");
    }

    static void defaultVersionMatchesExplicit2008() throws Exception {
        List<Token> defaultTokens = VhdlLexer.tokenizeVhdl("entity top is end entity top;");
        List<Token> explicitTokens = VhdlLexer.tokenizeVhdl("entity top is end entity top;", "2008");

        expect(explicitTokens).toBe(defaultTokens);
    }

    static void rejectsUnknownVersion() throws Exception {
        Runnable tokenize = () -> VhdlLexer.tokenizeVhdl("entity top is end entity top;", "2099");

        expectThrown(tokenize::run).toThrow(IllegalArgumentException.class);
        expectThrown(tokenize::run).toThrow("Unknown VHDL version");
    }
}
