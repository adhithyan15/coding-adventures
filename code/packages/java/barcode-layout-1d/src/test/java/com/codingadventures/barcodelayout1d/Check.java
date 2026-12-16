package com.codingadventures.barcodelayout1d;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import java.util.Arrays;
import java.util.Objects;

/**
 * Assertion helpers with the familiar assert* vocabulary, implemented on the
 * in-repo test-bootstrap {@code expect(...)} API. Every failure surfaces as a
 * {@link BootstrapAssertionError}, which the suite reports as a TAP
 * {@code not ok}.
 */
final class Check {
    private Check() {}

    private static String prefix(String message) {
        return message == null ? "" : message + ": ";
    }

    private static void guard(String message, Runnable assertion) {
        try {
            assertion.run();
        } catch (BootstrapAssertionError e) {
            throw message == null ? e : new BootstrapAssertionError(prefix(message) + e.getMessage());
        }
    }

    static void fail(String message) {
        throw new BootstrapAssertionError(message);
    }

    static void assertTrue(boolean condition) {
        expect(condition).toBeTrue();
    }

    static void assertTrue(boolean condition, String message) {
        guard(message, () -> expect(condition).toBeTrue());
    }

    static void assertFalse(boolean condition) {
        expect(condition).toBeFalse();
    }

    static void assertFalse(boolean condition, String message) {
        guard(message, () -> expect(condition).toBeFalse());
    }

    static void assertNull(Object actual) {
        expect(actual).toBeNull();
    }

    static void assertNull(Object actual, String message) {
        guard(message, () -> expect(actual).toBeNull());
    }

    static void assertNotNull(Object actual) {
        expect(actual).toBeNotNull();
    }

    static void assertNotNull(Object actual, String message) {
        guard(message, () -> expect(actual).toBeNotNull());
    }

    static void assertSame(Object expected, Object actual) {
        expect(actual).toBeSameAs(expected);
    }

    static void assertNotEquals(Object unexpected, Object actual) {
        expect(actual).not().toBe(unexpected);
    }

    static void assertEquals(long expected, long actual) {
        expect(actual).toBe(expected);
    }

    static void assertEquals(long expected, long actual, String message) {
        guard(message, () -> expect(actual).toBe(expected));
    }

    static void assertEquals(Object expected, Object actual) {
        expect(actual).toBe(expected);
    }

    static void assertEquals(Object expected, Object actual, String message) {
        guard(message, () -> expect(actual).toBe(expected));
    }

    static void assertEquals(double expected, double actual) {
        assertEquals(expected, actual, null);
    }

    static void assertEquals(double expected, double actual, String message) {
        if (Double.doubleToLongBits(expected) != Double.doubleToLongBits(actual)) {
            throw new BootstrapAssertionError(prefix(message) + "expected " + expected + " but was " + actual);
        }
    }

    static void assertEquals(double expected, double actual, double delta) {
        assertEquals(expected, actual, delta, null);
    }

    static void assertEquals(double expected, double actual, double delta, String message) {
        boolean same = Double.compare(expected, actual) == 0
                || Math.abs(expected - actual) <= delta
                || (Double.isNaN(expected) && Double.isNaN(actual));
        if (!same) {
            throw new BootstrapAssertionError(
                    prefix(message) + "expected " + expected + " but was " + actual + " (delta " + delta + ")");
        }
    }

    static void assertArrayEquals(byte[] expected, byte[] actual) {
        assertTrue(Arrays.equals(expected, actual),
                "expected " + Arrays.toString(expected) + " but was " + Arrays.toString(actual));
    }

    static void assertArrayEquals(byte[] expected, byte[] actual, String message) {
        assertTrue(Arrays.equals(expected, actual),
                prefix(message) + "expected " + Arrays.toString(expected) + " but was " + Arrays.toString(actual));
    }

    static void assertArrayEquals(int[] expected, int[] actual) {
        assertTrue(Arrays.equals(expected, actual),
                "expected " + Arrays.toString(expected) + " but was " + Arrays.toString(actual));
    }

    static void assertArrayEquals(long[] expected, long[] actual) {
        assertTrue(Arrays.equals(expected, actual),
                "expected " + Arrays.toString(expected) + " but was " + Arrays.toString(actual));
    }

    static void assertArrayEquals(double[] expected, double[] actual) {
        assertEquals(expected.length, actual.length, "array length");
        for (int i = 0; i < expected.length; i++) {
            assertEquals(expected[i], actual[i], "array element " + i);
        }
    }

    static void assertArrayEquals(double[] expected, double[] actual, double delta) {
        assertEquals(expected.length, actual.length, "array length");
        for (int i = 0; i < expected.length; i++) {
            assertEquals(expected[i], actual[i], delta, "array element " + i);
        }
    }

    static void assertArrayEquals(Object[] expected, Object[] actual) {
        assertTrue(Arrays.deepEquals(expected, actual),
                "expected " + Arrays.deepToString(expected) + " but was " + Arrays.deepToString(actual));
    }

    /** Runs {@code action}, requiring it to throw {@code type} (or a subtype). */
    static <T extends Throwable> T assertThrows(Class<T> type, Expect.ThrowingRunnable action) {
        return assertThrows(type, action, null);
    }

    static <T extends Throwable> T assertThrows(Class<T> type, Expect.ThrowingRunnable action, String message) {
        Objects.requireNonNull(type, "type");
        Throwable caught = null;
        try {
            action.run();
        } catch (Throwable t) {
            caught = t;
        }
        if (caught == null) {
            throw new BootstrapAssertionError(prefix(message) + "expected " + type.getName() + " but nothing was thrown");
        }
        if (!type.isInstance(caught)) {
            throw new BootstrapAssertionError(
                    prefix(message) + "expected " + type.getName() + " but got " + caught.getClass().getName());
        }
        return type.cast(caught);
    }
}
