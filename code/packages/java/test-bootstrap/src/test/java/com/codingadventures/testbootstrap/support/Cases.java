package com.codingadventures.testbootstrap.support;

import com.codingadventures.testbootstrap.l0.Ctx;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.function.Function;

/**
 * Registers test bodies on an L0 {@link Suite} and counts them.
 *
 * <p>Every former JUnit {@code @Test} method becomes one {@link #add} call whose
 * id is {@code Class.method}. A body signals failure by throwing an {@link
 * AssertionError} (see {@link Assertions}); that is mapped to a {@code not ok}
 * verdict with the {@code not-deep-equal} failure id. Any other escaping
 * throwable is left to propagate so the runner reports it as a {@code panic}
 * failure, exactly as it does for consumer suites.
 *
 * <p>The running {@link #count()} is what {@code SelfTest} compares against the
 * number of TAP lines the runner emitted.
 */
public final class Cases {
  /** A test body; may throw anything. */
  @FunctionalInterface
  public interface Body {
    void run() throws Throwable;
  }

  private final Suite suite;
  private int count;

  public Cases(Suite suite) {
    this.suite = suite;
  }

  /** Number of cases handed to {@link #add} so far (including rejected duplicates). */
  public int count() {
    return count;
  }

  public void add(String id, Body body) {
    count++;
    suite.add(id, wrap(body));
  }

  /** A test body that needs a scratch directory (replaces JUnit's {@code @TempDir}). */
  @FunctionalInterface
  public interface DirBody {
    void run(java.nio.file.Path dir) throws Throwable;
  }

  /**
   * Registers a body that receives a fresh temporary directory, deleted after
   * the body finishes whether it passes or fails.
   */
  public void addWithTempDir(String id, DirBody body) {
    add(
        id,
        () -> {
          java.nio.file.Path dir = java.nio.file.Files.createTempDirectory("test-bootstrap-selftest");
          try {
            body.run(dir);
          } finally {
            try (var walk = java.nio.file.Files.walk(dir)) {
              for (java.nio.file.Path p : (Iterable<java.nio.file.Path>) walk.sorted(java.util.Comparator.reverseOrder())::iterator) {
                java.nio.file.Files.deleteIfExists(p);
              }
            }
          }
        });
  }

  /** Turns a throwing body into an L0 case function. */
  public static Function<Ctx, Verdict> wrap(Body body) {
    return ctx -> {
      try {
        body.run();
        return Verdict.PASS;
      } catch (AssertionError e) {
        return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, String.valueOf(e.getMessage()));
      } catch (RuntimeException | Error e) {
        throw e;
      } catch (Throwable t) {
        throw new IllegalStateException(t);
      }
    };
  }
}
