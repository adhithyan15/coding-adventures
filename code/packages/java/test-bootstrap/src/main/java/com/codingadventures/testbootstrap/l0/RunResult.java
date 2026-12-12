package com.codingadventures.testbootstrap.l0;

import java.util.List;
import java.util.Objects;

/** Combined summary and execution-ordered outcomes of a suite run. */
public record RunResult(Summary summary, List<Outcome> outcomes) {
  public RunResult {
    Objects.requireNonNull(summary, "summary must not be null");
    outcomes = List.copyOf(Objects.requireNonNull(outcomes, "outcomes must not be null"));
  }
}
