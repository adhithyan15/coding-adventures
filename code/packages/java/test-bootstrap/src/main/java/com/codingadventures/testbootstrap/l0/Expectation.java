package com.codingadventures.testbootstrap.l0;

import com.codingadventures.testbootstrap.tfv.Tfv;
import com.codingadventures.testbootstrap.tfv.TfvValue;
import java.lang.reflect.Array;
import java.math.BigDecimal;
import java.math.BigInteger;
import java.util.Collection;
import java.util.Map;
import java.util.Objects;

/**
 * Fluent Level 1 assertions built on TF01 deep equality (TF01f section 7).
 */
public final class Expectation<T> {
  private final T actual;
  private final boolean isNot;

  Expectation(T actual, boolean isNot) {
    this.actual = actual;
    this.isNot = isNot;
  }

  /** Returns an inverted expectation whose next assertion requires the opposite outcome. */
  public Expectation<T> not() {
    return new Expectation<>(actual, !isNot);
  }

  private void check(boolean pass, String message) {
    boolean effective = isNot ? !pass : pass;
    if (!effective) {
      throw new BootstrapAssertionError(isNot ? "not " + message : message);
    }
  }

  /**
   * Value identity: compares {@link Double}/{@link Float} with canonical
   * IEEE-754 bit equality ({@code -0.0 != +0.0}, {@code NaN == NaN}) and other
   * values with {@link Objects#equals(Object, Object)}.
   */
  public Expectation<T> toBe(Object expected) {
    boolean pass;
    if (actual instanceof Double a && expected instanceof Double b) {
      pass = Tfv.f64Equals(a, b);
    } else if (actual instanceof Float a && expected instanceof Float b) {
      pass = Tfv.f64Equals(a.doubleValue(), b.doubleValue());
    } else {
      pass = Objects.equals(actual, expected);
    }
    check(pass, "expected " + actual + " to be " + expected);
    return this;
  }

  /** Reference identity ({@code actual == expected}). */
  public Expectation<T> toBeSameAs(Object expected) {
    check(actual == expected, "expected " + actual + " to be same reference as " + expected);
    return this;
  }

  /** Pure TF01 deep equality via {@link Tfv#fromJava(Object)} and {@link Tfv#valuesEqual}. */
  public Expectation<T> toEqual(Object expected) {
    TfvValue actualVal = Tfv.fromJava(actual);
    TfvValue expectedVal = Tfv.fromJava(expected);
    boolean pass = Tfv.valuesEqual(actualVal, expectedVal);
    check(pass, "expected " + Tfv.encode(actualVal) + " to equal " + Tfv.encode(expectedVal));
    return this;
  }

  public Expectation<T> toBeNull() {
    check(actual == null, "expected " + actual + " to be null");
    return this;
  }

  public Expectation<T> toBeNotNull() {
    check(actual != null, "expected value not to be null");
    return this;
  }

  public Expectation<T> toBeTrue() {
    check(Boolean.TRUE.equals(actual), "expected " + actual + " to be true");
    return this;
  }

  public Expectation<T> toBeFalse() {
    check(Boolean.FALSE.equals(actual), "expected " + actual + " to be false");
    return this;
  }

  public Expectation<T> toBeTruthy() {
    check(isTruthy(actual), "expected " + actual + " to be truthy");
    return this;
  }

  public Expectation<T> toBeFalsy() {
    check(!isTruthy(actual), "expected " + actual + " to be falsy");
    return this;
  }

  public Expectation<T> toBeNaN() {
    boolean pass =
        (actual instanceof Double d && Double.isNaN(d))
            || (actual instanceof Float f && Float.isNaN(f));
    check(pass, "expected " + actual + " to be NaN");
    return this;
  }

  public Expectation<T> toBeGreaterThan(Number expected) {
    Objects.requireNonNull(expected, "expected must not be null");
    check(compareNumbers(actual, expected) > 0, "expected " + actual + " > " + expected);
    return this;
  }

  public Expectation<T> toBeGreaterThanOrEqual(Number expected) {
    Objects.requireNonNull(expected, "expected must not be null");
    check(compareNumbers(actual, expected) >= 0, "expected " + actual + " >= " + expected);
    return this;
  }

  public Expectation<T> toBeLessThan(Number expected) {
    Objects.requireNonNull(expected, "expected must not be null");
    check(compareNumbers(actual, expected) < 0, "expected " + actual + " < " + expected);
    return this;
  }

  public Expectation<T> toBeLessThanOrEqual(Number expected) {
    Objects.requireNonNull(expected, "expected must not be null");
    check(compareNumbers(actual, expected) <= 0, "expected " + actual + " <= " + expected);
    return this;
  }

  public Expectation<T> toBeCloseTo(double expected) {
    return toBeCloseTo(expected, 2);
  }

  public Expectation<T> toBeCloseTo(double expected, int precision) {
    if (!(actual instanceof Number n)) {
      throw new BootstrapAssertionError("toBeCloseTo requires a Number, got " + actual);
    }
    double tolerance = Math.pow(10.0, -precision) / 2.0;
    double diff = Math.abs(n.doubleValue() - expected);
    check(
        diff < tolerance,
        "expected " + n + " to be close to " + expected + " within tolerance " + tolerance);
    return this;
  }

  public Expectation<T> toContain(Object item) {
    boolean pass = false;
    if (actual instanceof String s && item instanceof String sub) {
      pass = s.contains(sub);
    } else if (actual instanceof Collection<?> col) {
      TfvValue itemVal = Tfv.fromJava(item);
      for (Object elem : col) {
        if (Tfv.valuesEqual(Tfv.fromJava(elem), itemVal)) {
          pass = true;
          break;
        }
      }
    } else if (actual instanceof Map<?, ?> map) {
      TfvValue itemVal = Tfv.fromJava(item);
      for (Object key : map.keySet()) {
        if (Tfv.valuesEqual(Tfv.fromJava(key), itemVal)) {
          pass = true;
          break;
        }
      }
    } else if (actual instanceof byte[] bytes && item instanceof Number n) {
      byte target = n.byteValue();
      for (byte b : bytes) {
        if (b == target) {
          pass = true;
          break;
        }
      }
    }
    check(pass, "expected " + actual + " to contain " + item);
    return this;
  }

  public Expectation<T> toHaveLength(int expectedLength) {
    int actualLength = lengthOf(actual);
    check(
        actualLength == expectedLength,
        "expected length " + expectedLength + ", got " + actualLength);
    return this;
  }

  public Expectation<T> toBeInstanceOf(Class<?> expectedType) {
    Objects.requireNonNull(expectedType, "expectedType must not be null");
    check(
        expectedType.isInstance(actual),
        "expected value to be instance of " + expectedType.getName());
    return this;
  }

  public Expectation<T> toThrow() {
    return toThrowInternal(null, null);
  }

  public Expectation<T> toThrow(Class<? extends Throwable> expectedType) {
    Objects.requireNonNull(expectedType, "expectedType must not be null");
    return toThrowInternal(expectedType, null);
  }

  public Expectation<T> toThrow(String expectedSubstring) {
    Objects.requireNonNull(expectedSubstring, "expectedSubstring must not be null");
    return toThrowInternal(null, expectedSubstring);
  }

  private Expectation<T> toThrowInternal(
      Class<? extends Throwable> expectedType, String expectedSubstring) {
    if (!(actual instanceof Expect.ThrowingRunnable runnable)) {
      throw new BootstrapAssertionError("toThrow requires a ThrowingRunnable");
    }
    Throwable caught = null;
    try {
      runnable.run();
    } catch (Throwable t) {
      caught = t;
    }
    if (caught == null) {
      check(false, "expected action to throw, but it returned normally");
      return this;
    }
    if (expectedType != null) {
      check(
          expectedType.isInstance(caught),
          "expected exception of type "
              + expectedType.getName()
              + ", got "
              + caught.getClass().getName());
      return this;
    }
    if (expectedSubstring != null) {
      String msg = caught.getMessage() == null ? "" : caught.getMessage();
      check(
          msg.contains(expectedSubstring),
          "expected error message to contain \"" + expectedSubstring + "\", got \"" + msg + "\"");
      return this;
    }
    check(true, "action threw " + caught.getClass().getName());
    return this;
  }

  private static boolean isTruthy(Object value) {
    if (value == null) {
      return false;
    }
    if (value instanceof Boolean b) {
      return b;
    }
    if (value instanceof Number n) {
      double d = n.doubleValue();
      return d != 0.0 && !Double.isNaN(d);
    }
    if (value instanceof String s) {
      return !s.isEmpty();
    }
    if (value instanceof Collection<?> c) {
      return !c.isEmpty();
    }
    if (value instanceof Map<?, ?> m) {
      return !m.isEmpty();
    }
    if (value.getClass().isArray()) {
      return Array.getLength(value) > 0;
    }
    return true;
  }

  private static int compareNumbers(Object left, Number right) {
    if (!(left instanceof Number l)) {
      throw new BootstrapAssertionError("numeric comparison requires a Number, got " + left);
    }
    return toBigDecimal(l).compareTo(toBigDecimal(right));
  }

  private static BigDecimal toBigDecimal(Number n) {
    if (n instanceof BigDecimal bd) {
      return bd;
    }
    if (n instanceof BigInteger bi) {
      return new BigDecimal(bi);
    }
    if (n instanceof Byte || n instanceof Short || n instanceof Integer || n instanceof Long) {
      return BigDecimal.valueOf(n.longValue());
    }
    double d = n.doubleValue();
    if (!Double.isFinite(d)) {
      throw new BootstrapAssertionError("numeric ordering does not support non-finite float: " + n);
    }
    return BigDecimal.valueOf(d);
  }

  private static int lengthOf(Object value) {
    if (value instanceof String s) {
      return s.length();
    }
    if (value instanceof Collection<?> c) {
      return c.size();
    }
    if (value instanceof Map<?, ?> m) {
      return m.size();
    }
    if (value != null && value.getClass().isArray()) {
      return Array.getLength(value);
    }
    throw new BootstrapAssertionError("toHaveLength requires a String, Collection, Map, or array");
  }
}
