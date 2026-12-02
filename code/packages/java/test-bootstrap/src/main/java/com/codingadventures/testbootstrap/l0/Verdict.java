package com.codingadventures.testbootstrap.l0;

import com.codingadventures.testbootstrap.tfv.Tfv;
import com.codingadventures.testbootstrap.tfv.TfvValue;
import java.util.Objects;

/**
 * The L0 verdict core (TF01 section 3).
 *
 * <p>Core functions are pure: they never throw, never print, and never read
 * ambient configuration. Each returns either {@link Pass} or {@link Fail}.
 *
 * <p>Note that {@link Fail} deliberately permits constructing an arbitrary
 * {@code failureId} string so that {@link Suite} can enforce
 * {@link FailureIds#isRegisteredFailureId(String)} at the TAP serialisation
 * boundary (TF01 section 5.3), even when a test callback returns a directly
 * constructed {@code Fail}.
 */
public sealed interface Verdict permits Verdict.Pass, Verdict.Fail {

  /** Singleton passing verdict. */
  Pass PASS = new Pass();

  /** A test check passed. */
  record Pass() implements Verdict {}

  /** A test check failed with a protocol failure ID and diagnostic message. */
  record Fail(String failureId, String message) implements Verdict {}

  static Pass pass() {
    return PASS;
  }

  static Fail fail(String failureId, String message) {
    return new Fail(failureId, message);
  }

  default boolean isPass() {
    return this instanceof Pass;
  }

  /**
   * Pure TF01 section 3.1 deep equality verdict.
   *
   * <pre>
   *   deepEqual(I5, I5)                                -> Pass
   *   deepEqual(D7ff8000000000000, D7ff0000000000001)  -> Pass (NaN == NaN)
   *   deepEqual(D8000000000000000, D0000000000000000)  -> Fail ("not-deep-equal")
   *   deepEqual(X61, S61)                              -> Fail ("not-deep-equal")
   * </pre>
   */
  static Verdict deepEqual(TfvValue actual, TfvValue expected) {
    Objects.requireNonNull(actual, "actual must not be null");
    Objects.requireNonNull(expected, "expected must not be null");
    if (Tfv.valuesEqual(actual, expected)) {
      return PASS;
    }
    return fail(
        FailureIds.NOT_DEEP_EQUAL,
        "expected " + Tfv.encode(expected) + ", got " + Tfv.encode(actual));
  }

  /**
   * Pure TF01 section 3.2 error-identity verdict.
   *
   * <pre>
   *   raised == null         -> Fail("no-error")
   *   raised == expectedId   -> Pass
   *   otherwise              -> Fail("wrong-error")
   * </pre>
   */
  static Verdict errorIs(String raised, String expectedId) {
    Objects.requireNonNull(expectedId, "expectedId must not be null");
    if (raised == null) {
      return fail(FailureIds.NO_ERROR, "expected error " + quote(expectedId) + ", none raised");
    }
    if (raised.equals(expectedId)) {
      return PASS;
    }
    return fail(
        FailureIds.WRONG_ERROR,
        "expected error " + quote(expectedId) + ", got " + quote(raised));
  }

  private static String quote(String s) {
    StringBuilder out = new StringBuilder(s.length() + 2);
    out.append('"');
    for (int i = 0; i < s.length(); i++) {
      char c = s.charAt(i);
      switch (c) {
        case '"' -> out.append("\\\"");
        case '\\' -> out.append("\\\\");
        case '\n' -> out.append("\\n");
        case '\r' -> out.append("\\r");
        case '\t' -> out.append("\\t");
        default -> out.append(c);
      }
    }
    out.append('"');
    return out.toString();
  }
}
