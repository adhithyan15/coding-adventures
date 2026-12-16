package com.codingadventures.conduit;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;

/**
 * Single entry point for the conduit suite, run on test-bootstrap's L0 runner
 * (no JUnit). It gathers the cases of every test class into one Suite. The
 * native library is required: a missing cdylib makes cases fail, not skip.
 */
public final class ConduitTest {

    private ConduitTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        HaltExceptionTest.register(suite);
        ResponsesTest.register(suite);
        RequestTest.register(suite);
        ApplicationTest.register(suite);
        ServerTest serverTest = new ServerTest();
        serverTest.register(suite);
        int code;
        try {
            code = L0Runner.runMain(suite, args);
        } finally {
            serverTest.shutdown();
        }
        System.exit(code);
    }
}
