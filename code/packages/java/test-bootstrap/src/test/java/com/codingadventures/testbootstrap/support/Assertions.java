package com.codingadventures.testbootstrap.support;

import java.util.Arrays;
import java.util.Objects;

/**
 * Minimal assertion helpers for test-bootstrap's own self-hosted suite.
 *
 * <p>The package used to import JUnit's {@code Assertions}. To remove JUnit
 * from the critical path without rewriting several hundred assertions (and so
 * risking a weakened check), these helpers keep the familiar names and
 * argument order: {@code assertEquals(expected, actual[, message])}.
 *
 * <p>They deliberately do NOT use {@code Expect} or any other class of the
 * runner under test. A failure is a plain {@link AssertionError}; {@link
 * Cases} turns that into an L0 {@code not ok} verdict. Keeping the assertion
 * layer independent of the harness it checks means a bug in {@code Expect}
 * cannot make this suite pass vacuously.
 *
 * <pre>
 *   assertEquals(4, 2 + 2);                 // ok
 *   assertEquals(4, 2 + 3, "sum");          // AssertionError: sum ==> expected: &lt;4&gt; but was: &lt;5&gt;
 *   assertThrows(IOException.class, body);  // returns the exception for further checks
 * </pre>
 */
public final class Assertions {
  private Assertions() {}

  /** A body that may throw anything, used by {@link #assertThrows}. */
  @FunctionalInterface
  public interface Executable {
    void execute() throws Throwable;
  }

  private static String prefix(String message) {
    return message == null || message.isEmpty() ? "" : message + " ==> ";
  }

  private static AssertionError failure(String message, String detail) {
    return new AssertionError(prefix(message) + detail);
  }

  public static void fail(String message) {
    throw new AssertionError(message);
  }

  public static void assertTrue(boolean condition) {
    assertTrue(condition, null);
  }

  public static void assertTrue(boolean condition, String message) {
    if (!condition) {
      throw failure(message, "expected: <true> but was: <false>");
    }
  }

  public static void assertFalse(boolean condition) {
    assertFalse(condition, null);
  }

  public static void assertFalse(boolean condition, String message) {
    if (condition) {
      throw failure(message, "expected: <false> but was: <true>");
    }
  }

  public static void assertNull(Object actual) {
    assertNull(actual, null);
  }

  public static void assertNull(Object actual, String message) {
    if (actual != null) {
      throw failure(message, "expected: <null> but was: <" + actual + ">");
    }
  }

  public static void assertNotNull(Object actual) {
    assertNotNull(actual, null);
  }

  public static void assertNotNull(Object actual, String message) {
    if (actual == null) {
      throw failure(message, "expected: not <null>");
    }
  }

  public static void assertEquals(Object expected, Object actual) {
    assertEquals(expected, actual, null);
  }

  public static void assertEquals(Object expected, Object actual, String message) {
    if (!Objects.equals(expected, actual)) {
      throw failure(message, "expected: <" + expected + "> but was: <" + actual + ">");
    }
  }

  public static void assertEquals(long expected, long actual) {
    assertEquals(expected, actual, null);
  }

  public static void assertEquals(long expected, long actual, String message) {
    if (expected != actual) {
      throw failure(message, "expected: <" + expected + "> but was: <" + actual + ">");
    }
  }

  // Mixed primitive/boxed overloads, as in JUnit, so that a call such as
  // assertEquals(7L, generic.value()) resolves without ambiguity. Boxed
  // operands compare by value; a null boxed operand never equals a primitive.
  public static void assertEquals(long expected, Long actual) {
    assertEquals((Object) Long.valueOf(expected), (Object) actual, null);
  }

  public static void assertEquals(long expected, Long actual, String message) {
    assertEquals((Object) Long.valueOf(expected), (Object) actual, message);
  }

  public static void assertEquals(Long expected, long actual) {
    assertEquals((Object) expected, (Object) Long.valueOf(actual), null);
  }

  public static void assertEquals(Long expected, long actual, String message) {
    assertEquals((Object) expected, (Object) Long.valueOf(actual), message);
  }

  public static void assertEquals(Long expected, Long actual) {
    assertEquals((Object) expected, (Object) actual, null);
  }

  public static void assertEquals(Long expected, Long actual, String message) {
    assertEquals((Object) expected, (Object) actual, message);
  }

  public static void assertEquals(int expected, Integer actual) {
    assertEquals((Object) Integer.valueOf(expected), (Object) actual, null);
  }

  public static void assertEquals(int expected, Integer actual, String message) {
    assertEquals((Object) Integer.valueOf(expected), (Object) actual, message);
  }

  public static void assertEquals(Integer expected, int actual) {
    assertEquals((Object) expected, (Object) Integer.valueOf(actual), null);
  }

  public static void assertEquals(Integer expected, int actual, String message) {
    assertEquals((Object) expected, (Object) Integer.valueOf(actual), message);
  }

  public static void assertEquals(Integer expected, Integer actual) {
    assertEquals((Object) expected, (Object) actual, null);
  }

  public static void assertEquals(Integer expected, Integer actual, String message) {
    assertEquals((Object) expected, (Object) actual, message);
  }

  public static void assertNotEquals(Object unexpected, Object actual) {
    assertNotEquals(unexpected, actual, null);
  }

  public static void assertNotEquals(Object unexpected, Object actual, String message) {
    if (Objects.equals(unexpected, actual)) {
      throw failure(message, "expected: not equal but was: <" + actual + ">");
    }
  }

  public static void assertSame(Object expected, Object actual) {
    assertSame(expected, actual, null);
  }

  public static void assertSame(Object expected, Object actual, String message) {
    if (expected != actual) {
      throw failure(message, "expected: same instance <" + expected + "> but was: <" + actual + ">");
    }
  }

  public static void assertNotSame(Object unexpected, Object actual) {
    assertNotSame(unexpected, actual, null);
  }

  public static void assertNotSame(Object unexpected, Object actual, String message) {
    if (unexpected == actual) {
      throw failure(message, "expected: not same instance");
    }
  }

  public static void assertArrayEquals(byte[] expected, byte[] actual) {
    assertArrayEquals(expected, actual, null);
  }

  public static void assertArrayEquals(byte[] expected, byte[] actual, String message) {
    if (!Arrays.equals(expected, actual)) {
      throw failure(
          message, "arrays differ: expected " + Arrays.toString(expected) + " but was " + Arrays.toString(actual));
    }
  }

  public static void assertArrayEquals(int[] expected, int[] actual) {
    assertArrayEquals(expected, actual, null);
  }

  public static void assertArrayEquals(int[] expected, int[] actual, String message) {
    if (!Arrays.equals(expected, actual)) {
      throw failure(
          message, "arrays differ: expected " + Arrays.toString(expected) + " but was " + Arrays.toString(actual));
    }
  }

  public static void assertArrayEquals(long[] expected, long[] actual) {
    assertArrayEquals(expected, actual, null);
  }

  public static void assertArrayEquals(long[] expected, long[] actual, String message) {
    if (!Arrays.equals(expected, actual)) {
      throw failure(
          message, "arrays differ: expected " + Arrays.toString(expected) + " but was " + Arrays.toString(actual));
    }
  }

  public static void assertArrayEquals(Object[] expected, Object[] actual) {
    assertArrayEquals(expected, actual, null);
  }

  public static void assertArrayEquals(Object[] expected, Object[] actual, String message) {
    if (!Arrays.deepEquals(expected, actual)) {
      throw failure(
          message,
          "arrays differ: expected "
              + Arrays.deepToString(expected)
              + " but was "
              + Arrays.deepToString(actual));
    }
  }

  /**
   * Runs {@code body} and requires it to throw an instance of {@code type}
   * (subclasses accepted, as in JUnit). Returns the exception so callers can
   * inspect its message or cause. A different exception type, or none at all,
   * is an assertion failure.
   */
  public static <T extends Throwable> T assertThrows(Class<T> type, Executable body) {
    return assertThrows(type, body, null);
  }

  public static <T extends Throwable> T assertThrows(Class<T> type, Executable body, String message) {
    try {
      body.execute();
    } catch (Throwable t) {
      if (type.isInstance(t)) {
        return type.cast(t);
      }
      AssertionError wrong =
          failure(message, "expected " + type.getName() + " but " + t.getClass().getName() + " was thrown");
      wrong.initCause(t);
      throw wrong;
    }
    throw failure(message, "expected " + type.getName() + " to be thrown, but nothing was thrown");
  }
}
