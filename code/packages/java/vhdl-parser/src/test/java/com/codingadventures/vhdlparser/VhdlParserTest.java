package com.codingadventures.vhdlparser;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.parser.ASTNode;

public final class VhdlParserTest {

    private VhdlParserTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "parsesSimpleEntity", VhdlParserTest::parsesSimpleEntity);
        add(suite, "defaultVersionMatchesExplicit2008", VhdlParserTest::defaultVersionMatchesExplicit2008);
        add(suite, "rejectsUnknownVersion", VhdlParserTest::rejectsUnknownVersion);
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

    static void parsesSimpleEntity() throws Exception {
        ASTNode ast = VhdlParser.parseVhdl("entity top is end entity top;");

        expect(ast.getRuleName()).toBe("design_file");
        expect(ast.descendantCount() > 0).toBeTrue();
    }

    static void defaultVersionMatchesExplicit2008() throws Exception {
        ASTNode defaultAst = VhdlParser.parseVhdl("entity top is end entity top;");
        ASTNode explicitAst = VhdlParser.parseVhdl("entity top is end entity top;", "2008");

        expect(explicitAst.getRuleName()).toBe(defaultAst.getRuleName());
    }

    static void rejectsUnknownVersion() throws Exception {
        Runnable parse = () -> VhdlParser.parseVhdl("entity top is end entity top;", "2099");

        expectThrown(parse::run).toThrow(IllegalArgumentException.class);
        expectThrown(parse::run).toThrow("Unknown VHDL version");
    }
}
