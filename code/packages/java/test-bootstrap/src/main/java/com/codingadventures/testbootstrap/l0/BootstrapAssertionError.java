package com.codingadventures.testbootstrap.l0;

import java.io.Serial;

/**
 * Assertion error thrown by Level 1 {@link Expect} matchers on failure.
 */
public final class BootstrapAssertionError extends AssertionError {
  @Serial private static final long serialVersionUID = 1L;

  public BootstrapAssertionError(String message) {
    super(message);
  }
}
