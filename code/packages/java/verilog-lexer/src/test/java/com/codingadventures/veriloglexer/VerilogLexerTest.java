package com.codingadventures.veriloglexer;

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

public final class VerilogLexerTest {

    private VerilogLexerTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "tokenizesModuleDeclaration", VerilogLexerTest::tokenizesModuleDeclaration);
        add(suite, "defaultVersionMatchesExplicit2005", VerilogLexerTest::defaultVersionMatchesExplicit2005);
        add(suite, "rejectsUnknownVersion", VerilogLexerTest::rejectsUnknownVersion);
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

    static void tokenizesModuleDeclaration() throws Exception {
        List<Token> tokens = VerilogLexer.tokenizeVerilog("module top; endmodule");

        expect(tokens.get(0).getType()).toBe(TokenType.KEYWORD);
        expect(tokens.get(0).getValue()).toBe("module");
        expect(tokens.get(1).effectiveTypeName()).toBe("NAME");
        expect(tokens.get(1).getValue()).toBe("top");
    }

    static void defaultVersionMatchesExplicit2005() throws Exception {
        List<Token> defaultTokens = VerilogLexer.tokenizeVerilog("module top; endmodule");
        List<Token> explicitTokens = VerilogLexer.tokenizeVerilog("module top; endmodule", "2005");

        expect(explicitTokens).toBe(defaultTokens);
    }

    static void rejectsUnknownVersion() throws Exception {
        Runnable tokenize = () -> VerilogLexer.tokenizeVerilog("module top; endmodule", "2099");

        expectThrown(tokenize::run).toThrow(IllegalArgumentException.class);
        expectThrown(tokenize::run).toThrow("Unknown Verilog version");
    }
}
