package com.codingadventures.testbootstrap.l0;

/** Tally of an L0 suite execution. */
public record Summary(int passed, int failed, boolean bailed) {

  /** 0 when every test passed and no bail-out occurred, 1 otherwise. */
  public int exitCode() {
    return (bailed || failed > 0) ? 1 : 0;
  }
}
