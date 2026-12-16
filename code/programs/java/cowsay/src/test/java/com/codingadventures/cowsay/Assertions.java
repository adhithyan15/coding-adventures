package com.codingadventures.cowsay;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect.ThrowingRunnable;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.Arrays;
import java.util.function.Supplier;

/**
 * Tiny assertion vocabulary for this package's suite, layered on test-bootstrap's
 * {@code expect(...)} matchers. Each helper either returns normally or throws a
 * {@link BootstrapAssertionError}, which the suite's {@code add(...)} wrapper turns
 * into a failing TAP verdict. Equality goes through {@code toBe}, which is
 * {@code Objects.equals} (bitwise for floating point), so boxed {@code Integer}
 * and {@code Long} values never compare equal by accident.
 */
final class Assertions {
    private Assertions() {}

    private static String pre(String message) {
        return message == null ? "" : message + " ==> ";
    }

    private static BootstrapAssertionError err(String message, String detail) {
        return new BootstrapAssertionError(pre(message) + detail);
    }

    // ---- fail ------------------------------------------------------------

    static void fail(String message) {
        throw new BootstrapAssertionError(message);
    }

    static <V> V fail(Throwable cause) {
        throw new BootstrapAssertionError("failed with " + cause);
    }

    // ---- equality --------------------------------------------------------

    private static void eq(Object expected, Object actual, String message) {
        try {
            expect(actual).toBe(expected);
        } catch (BootstrapAssertionError e) {
            throw err(message, e.getMessage());
        }
    }

    static void assertEquals(Object expected, Object actual) { eq(expected, actual, null); }
    static void assertEquals(Object expected, Object actual, String message) { eq(expected, actual, message); }
    static void assertEquals(Object expected, Object actual, Supplier<String> message) { eq(expected, actual, message.get()); }

    static void assertEquals(int expected, int actual) { eq(expected, actual, null); }
    static void assertEquals(int expected, int actual, String message) { eq(expected, actual, message); }
    static void assertEquals(int expected, Integer actual) { eq(expected, actual, null); }
    static void assertEquals(int expected, Integer actual, String message) { eq(expected, actual, message); }
    static void assertEquals(Integer expected, int actual) { eq(expected, actual, null); }
    static void assertEquals(Integer expected, int actual, String message) { eq(expected, actual, message); }
    static void assertEquals(Integer expected, Integer actual) { eq(expected, actual, null); }
    static void assertEquals(Integer expected, Integer actual, String message) { eq(expected, actual, message); }

    static void assertEquals(long expected, long actual) { eq(expected, actual, null); }
    static void assertEquals(long expected, long actual, String message) { eq(expected, actual, message); }
    static void assertEquals(long expected, Long actual) { eq(expected, actual, null); }
    static void assertEquals(long expected, Long actual, String message) { eq(expected, actual, message); }
    static void assertEquals(Long expected, long actual) { eq(expected, actual, null); }
    static void assertEquals(Long expected, long actual, String message) { eq(expected, actual, message); }

    static void assertEquals(byte expected, byte actual) { eq(expected, actual, null); }
    static void assertEquals(byte expected, byte actual, String message) { eq(expected, actual, message); }
    static void assertEquals(short expected, short actual) { eq(expected, actual, null); }
    static void assertEquals(short expected, short actual, String message) { eq(expected, actual, message); }
    static void assertEquals(char expected, char actual) { eq(expected, actual, null); }
    static void assertEquals(char expected, char actual, String message) { eq(expected, actual, message); }

    static void assertEquals(double expected, double actual) { eq(expected, actual, null); }
    static void assertEquals(double expected, double actual, String message) { eq(expected, actual, message); }
    static void assertEquals(float expected, float actual) { eq(expected, actual, null); }
    static void assertEquals(float expected, float actual, String message) { eq(expected, actual, message); }

    static void assertEquals(double expected, double actual, double delta) { near(expected, actual, delta, null); }
    static void assertEquals(double expected, double actual, double delta, String message) { near(expected, actual, delta, message); }
    static void assertEquals(float expected, float actual, float delta) { near(expected, actual, delta, null); }
    static void assertEquals(float expected, float actual, float delta, String message) { near(expected, actual, delta, message); }

    private static void near(double expected, double actual, double delta, String message) {
        boolean same = Double.doubleToLongBits(expected) == Double.doubleToLongBits(actual)
            || Math.abs(expected - actual) <= delta;
        if (!same) {
            throw err(message, "expected " + expected + " but was " + actual + " (delta " + delta + ")");
        }
    }

    static void assertNotEquals(Object unexpected, Object actual) { neq(unexpected, actual, null); }
    static void assertNotEquals(Object unexpected, Object actual, String message) { neq(unexpected, actual, message); }
    static void assertNotEquals(int unexpected, int actual) { neq(unexpected, actual, null); }
    static void assertNotEquals(int unexpected, int actual, String message) { neq(unexpected, actual, message); }
    static void assertNotEquals(long unexpected, long actual) { neq(unexpected, actual, null); }
    static void assertNotEquals(long unexpected, long actual, String message) { neq(unexpected, actual, message); }
    static void assertNotEquals(double unexpected, double actual) { neq(unexpected, actual, null); }
    static void assertNotEquals(double unexpected, double actual, String message) { neq(unexpected, actual, message); }

    private static void neq(Object unexpected, Object actual, String message) {
        try {
            expect(actual).not().toBe(unexpected);
        } catch (BootstrapAssertionError e) {
            throw err(message, e.getMessage());
        }
    }

    // ---- booleans, null, identity ---------------------------------------

    static void assertTrue(boolean condition) { assertTrue(condition, (String) null); }
    static void assertTrue(boolean condition, String message) {
        if (!condition) throw err(message, "expected true but was false");
    }
    static void assertTrue(boolean condition, Supplier<String> message) { assertTrue(condition, message.get()); }

    static void assertFalse(boolean condition) { assertFalse(condition, (String) null); }
    static void assertFalse(boolean condition, String message) {
        if (condition) throw err(message, "expected false but was true");
    }
    static void assertFalse(boolean condition, Supplier<String> message) { assertFalse(condition, message.get()); }

    static void assertNull(Object actual) { assertNull(actual, (String) null); }
    static void assertNull(Object actual, String message) {
        if (actual != null) throw err(message, "expected null but was " + actual);
    }

    static void assertNotNull(Object actual) { assertNotNull(actual, (String) null); }
    static void assertNotNull(Object actual, String message) {
        if (actual == null) throw err(message, "expected a non-null value");
    }

    static void assertSame(Object expected, Object actual) { assertSame(expected, actual, null); }
    static void assertSame(Object expected, Object actual, String message) {
        if (expected != actual) throw err(message, "expected same reference as " + expected + " but was " + actual);
    }

    static void assertNotSame(Object unexpected, Object actual) { assertNotSame(unexpected, actual, null); }
    static void assertNotSame(Object unexpected, Object actual, String message) {
        if (unexpected == actual) throw err(message, "expected a different reference than " + unexpected);
    }

    static <T> T assertInstanceOf(Class<T> type, Object actual) { return assertInstanceOf(type, actual, null); }
    static <T> T assertInstanceOf(Class<T> type, Object actual, String message) {
        if (!type.isInstance(actual)) {
            throw err(message, "expected instance of " + type.getName() + " but was "
                + (actual == null ? "null" : actual.getClass().getName()));
        }
        return type.cast(actual);
    }

    // ---- arrays ----------------------------------------------------------

    private static void arr(boolean same, String expected, String actual, String message) {
        if (!same) throw err(message, "arrays differ: expected " + expected + " but was " + actual);
    }

    static void assertArrayEquals(byte[] e, byte[] a) { assertArrayEquals(e, a, (String) null); }
    static void assertArrayEquals(byte[] e, byte[] a, String m) { arr(Arrays.equals(e, a), Arrays.toString(e), Arrays.toString(a), m); }
    static void assertArrayEquals(int[] e, int[] a) { assertArrayEquals(e, a, (String) null); }
    static void assertArrayEquals(int[] e, int[] a, String m) { arr(Arrays.equals(e, a), Arrays.toString(e), Arrays.toString(a), m); }
    static void assertArrayEquals(long[] e, long[] a) { assertArrayEquals(e, a, (String) null); }
    static void assertArrayEquals(long[] e, long[] a, String m) { arr(Arrays.equals(e, a), Arrays.toString(e), Arrays.toString(a), m); }
    static void assertArrayEquals(char[] e, char[] a) { assertArrayEquals(e, a, (String) null); }
    static void assertArrayEquals(char[] e, char[] a, String m) { arr(Arrays.equals(e, a), Arrays.toString(e), Arrays.toString(a), m); }
    static void assertArrayEquals(boolean[] e, boolean[] a) { assertArrayEquals(e, a, (String) null); }
    static void assertArrayEquals(boolean[] e, boolean[] a, String m) { arr(Arrays.equals(e, a), Arrays.toString(e), Arrays.toString(a), m); }
    static void assertArrayEquals(Object[] e, Object[] a) { assertArrayEquals(e, a, (String) null); }
    static void assertArrayEquals(Object[] e, Object[] a, String m) { arr(Arrays.deepEquals(e, a), Arrays.deepToString(e), Arrays.deepToString(a), m); }

    // ---- exceptions ------------------------------------------------------

    static <T extends Throwable> T assertThrows(Class<T> type, ThrowingRunnable body) {
        return assertThrows(type, body, null);
    }

    static <T extends Throwable> T assertThrows(Class<T> type, ThrowingRunnable body, String message) {
        Throwable thrown = null;
        try {
            body.run();
        } catch (BootstrapAssertionError e) {
            throw e; // an assertion inside the body is a genuine failure, not "the expected throw"
        } catch (Throwable t) {
            thrown = t;
        }
        // Checked outside the try so this failure cannot be swallowed by the catch above.
        if (thrown == null) {
            throw err(message, "expected " + type.getName() + " to be thrown, but nothing was thrown");
        }
        if (!type.isInstance(thrown)) {
            throw err(message, "expected " + type.getName() + " but " + thrown.getClass().getName()
                + " was thrown: " + thrown.getMessage());
        }
        return type.cast(thrown);
    }

    static void assertDoesNotThrow(ThrowingRunnable body) {
        try {
            body.run();
        } catch (BootstrapAssertionError e) {
            throw e;
        } catch (Throwable t) {
            throw new BootstrapAssertionError("expected no exception but got " + t);
        }
    }

    // ---- suite registration ---------------------------------------------

    /**
     * Registers one test body as an L0 case. A {@link BootstrapAssertionError}
     * (a failed assertion) becomes a NOT_DEEP_EQUAL verdict; any other
     * throwable is reported as a PANIC verdict.
     */
    static void addCase(Suite suite, String id, ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, String.valueOf(e.getMessage()));
            } catch (Throwable t) {
                return Verdict.fail(FailureIds.PANIC, t.toString());
            }
        });
    }

    // ---- temporary directories (replaces JUnit's @TempDir) ---------------

    /** Body of a test that needs scratch directories. */
    @FunctionalInterface
    interface TempDirBody {
        void run(java.nio.file.Path[] dirs) throws Throwable;
    }

    /** Creates {@code count} temp directories, runs the body, then deletes them. */
    static void withTempDirs(int count, TempDirBody body) throws Throwable {
        java.nio.file.Path[] dirs = new java.nio.file.Path[count];
        try {
            for (int i = 0; i < count; i++) {
                dirs[i] = java.nio.file.Files.createTempDirectory("test-bootstrap-");
            }
            body.run(dirs);
        } finally {
            for (java.nio.file.Path d : dirs) {
                if (d != null) deleteTree(d);
            }
        }
    }

    private static void deleteTree(java.nio.file.Path root) throws java.io.IOException {
        try (var walk = java.nio.file.Files.walk(root)) {
            for (java.nio.file.Path p : (Iterable<java.nio.file.Path>) walk.sorted(java.util.Comparator.reverseOrder())::iterator) {
                java.nio.file.Files.deleteIfExists(p);
            }
        }
    }
}
