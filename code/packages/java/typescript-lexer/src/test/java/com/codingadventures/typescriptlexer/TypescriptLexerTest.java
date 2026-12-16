package com.codingadventures.typescriptlexer;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

public final class TypescriptLexerTest {

    private TypescriptLexerTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "pingReturnsPackageName", TypescriptLexerTest::pingReturnsPackageName);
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

    static void pingReturnsPackageName() {
        expect(new TypescriptLexer().ping()).toEqual("typescript-lexer");
    }
}
