package com.codingadventures.testbootstrap.l0;

import com.codingadventures.testbootstrap.tfv.TfvValue;

/**
 * Per-test execution context passed to each test body (TF01 section 5.2, 8.4).
 *
 * <p>Tests reach {@code deepEqual} and {@code errorIs} through {@code Ctx}
 * rather than calling {@link Verdict} directly so that {@code --sabotage always-pass}
 * can replace only the core's verdicts while preserving {@link #seed()},
 * panic containment, and the failure-ID serialisation boundary.
 */
public final class Ctx {
  private final long seed;
  private final boolean sabotage;

  public Ctx(long seed, boolean sabotage) {
    this.seed = seed;
    this.sabotage = sabotage;
  }

  /** This test's isolated sub-seed (unsigned 64-bit value stored in {@code long}). */
  public long seed() {
    return seed;
  }

  public boolean isSabotage() {
    return sabotage;
  }

  /** {@link Verdict#deepEqual(TfvValue, TfvValue)}, or {@link Verdict#PASS} under sabotage. */
  public Verdict deepEqual(TfvValue actual, TfvValue expected) {
    if (sabotage) {
      return Verdict.PASS;
    }
    return Verdict.deepEqual(actual, expected);
  }

  /** {@link Verdict#errorIs(String, String)}, or {@link Verdict#PASS} under sabotage. */
  public Verdict errorIs(String raised, String expectedId) {
    if (sabotage) {
      return Verdict.PASS;
    }
    return Verdict.errorIs(raised, expectedId);
  }
}
