package com.codingadventures.testbootstrap.l0;

import java.util.Objects;

/** One executed test's recorded verdict in execution order. */
public record Outcome(String id, Verdict verdict) {
  public Outcome {
    Objects.requireNonNull(id, "id must not be null");
    Objects.requireNonNull(verdict, "verdict must not be null");
  }

  /** True when the runner reported {@code ok} for this test. */
  public boolean passed() {
    return verdict.isPass();
  }
}
