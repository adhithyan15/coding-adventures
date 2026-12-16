package com.codingadventures.conduit;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

/**
 * Tiny shared helpers for the conduit suites, which run on test-bootstrap's L0
 * runner (no JUnit): case registration and a message-carrying assertion.
 */
final class TestKit {

    private TestKit() {}

    /** Registers {@code body} as one case; assertion failures and throws fail it. */
    static void add(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Throwable t) {
                return Verdict.fail(FailureIds.PANIC, t.toString());
            }
        });
    }

    /** Asserts {@code cond}, reporting {@code message} when it does not hold. */
    static void require(boolean cond, String message) {
        if (!cond) {
            throw new BootstrapAssertionError(message);
        }
    }
}
