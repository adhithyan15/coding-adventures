package com.codingadventures.algolparser;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.parser.ASTNode;

public final class AlgolParserTest {

    private AlgolParserTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "parsesMinimalProgram", AlgolParserTest::parsesMinimalProgram);
        add(suite, "defaultVersionMatchesExplicitAlgol60", AlgolParserTest::defaultVersionMatchesExplicitAlgol60);
        add(suite, "rejectsUnknownVersion", AlgolParserTest::rejectsUnknownVersion);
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

    static void parsesMinimalProgram() throws Exception {
        ASTNode ast = AlgolParser.parseAlgol("begin integer x; x := 42 end");

        expect(ast.getRuleName()).toBe("program");
        expect(ast.descendantCount() > 0).toBeTrue();
    }

    static void defaultVersionMatchesExplicitAlgol60() throws Exception {
        ASTNode defaultAst = AlgolParser.parseAlgol("begin integer x; x := 42 end");
        ASTNode explicitAst = AlgolParser.parseAlgol("begin integer x; x := 42 end", "algol60");

        expect(explicitAst.getRuleName()).toBe(defaultAst.getRuleName());
    }

    static void rejectsUnknownVersion() throws Exception {
        Runnable parse = () -> AlgolParser.parseAlgol("begin integer x; x := 42 end", "algol68");

        expectThrown(parse::run).toThrow(IllegalArgumentException.class);
        expectThrown(parse::run).toThrow("Unknown ALGOL version");
    }
}
