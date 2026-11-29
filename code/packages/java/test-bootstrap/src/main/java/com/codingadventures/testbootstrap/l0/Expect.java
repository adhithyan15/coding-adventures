package com.codingadventures.testbootstrap.l0;

import java.util.Objects;

/**
 * Level 1 fluent assertion entry point (TF01f section 7).
 *
 * <pre>
 *   expect(2 + 2).toBe(4);
 *   expect(-0.0).not().toEqual(0.0);
 *   expectThrown(() -> { throw new IllegalStateException("boom"); }).toThrow("boom");
 * </pre>
 */
public final class Expect {
  private Expect() {}

  /** Action expected to throw or return normally when checked via {@link #expectThrown}. */
  @FunctionalInterface
  public interface ThrowingRunnable {
    void run() throws Throwable;
  }

  /** Wraps {@code actual} in a fluent {@link Expectation}. */
  public static <T> Expectation<T> expect(T actual) {
    return new Expectation<>(actual, false);
  }

  /** Wraps a throwing action in an {@link Expectation} for {@code toThrow} checks. */
  public static Expectation<ThrowingRunnable> expectThrown(ThrowingRunnable action) {
    Objects.requireNonNull(action, "action must not be null");
    return new Expectation<>(action, false);
  }
}
