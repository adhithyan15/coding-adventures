package com.codingadventures.verilogparser;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.parser.ASTNode;

public final class VerilogParserTest {

    private VerilogParserTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "parsesSimpleModule", VerilogParserTest::parsesSimpleModule);
        add(suite, "defaultVersionMatchesExplicit2005", VerilogParserTest::defaultVersionMatchesExplicit2005);
        add(suite, "rejectsUnknownVersion", VerilogParserTest::rejectsUnknownVersion);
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

    static void parsesSimpleModule() throws Exception {
        ASTNode ast = VerilogParser.parseVerilog("module top; endmodule");

        expect(ast.getRuleName()).toBe("source_text");
        expect(ast.descendantCount() > 0).toBeTrue();
    }

    static void defaultVersionMatchesExplicit2005() throws Exception {
        ASTNode defaultAst = VerilogParser.parseVerilog("module top; endmodule");
        ASTNode explicitAst = VerilogParser.parseVerilog("module top; endmodule", "2005");

        expect(explicitAst.getRuleName()).toBe(defaultAst.getRuleName());
    }

    static void rejectsUnknownVersion() throws Exception {
        Runnable parse = () -> VerilogParser.parseVerilog("module top; endmodule", "2099");

        expectThrown(parse::run).toThrow(IllegalArgumentException.class);
        expectThrown(parse::run).toThrow("Unknown Verilog version");
    }
}
