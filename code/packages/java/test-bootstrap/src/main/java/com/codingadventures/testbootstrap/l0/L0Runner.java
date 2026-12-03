package com.codingadventures.testbootstrap.l0;

import java.io.IOException;
import java.io.OutputStream;
import java.io.OutputStreamWriter;
import java.io.PrintStream;
import java.io.Writer;
import java.nio.charset.StandardCharsets;
import java.util.Objects;

/**
 * Process-level runner for L0 {@link Suite}s (TF01 section 5.3).
 *
 * <p>Exit codes:
 *
 * <pre>
 *   0   every test passed and the complete TAP report flushed cleanly
 *   1   at least one test failed, a Bail out! occurred, or stdout failed
 *   2   command-line arguments could not be parsed (stdout stays empty)
 * </pre>
 */
public final class L0Runner {
  /** Exit status when CLI flags are invalid. */
  public static final int USAGE_EXIT = 2;

  private L0Runner() {}

  /** Parses {@code args} and executes {@code suite} against {@code System.out} / {@code System.err}. */
  public static int runMain(Suite suite, String[] args) {
    return runMain(suite, args, System.out, System.err);
  }

  /**
   * Parses {@code args}, executes {@code suite} writing UTF-8 TAP v14 to
   * {@code stdout}, and reports argument or I/O errors to {@code stderr}.
   */
  public static int runMain(Suite suite, String[] args, OutputStream stdout, PrintStream stderr) {
    Objects.requireNonNull(suite, "suite must not be null");
    Objects.requireNonNull(args, "args must not be null");
    Objects.requireNonNull(stdout, "stdout must not be null");
    Objects.requireNonNull(stderr, "stderr must not be null");

    final RunOptions options;
    try {
      options = RunOptions.parseArgs(args);
    } catch (IllegalArgumentException e) {
      stderr.println("test-bootstrap: " + e.getMessage());
      stderr.println("usage: <test runner> [--seed <u64>] [--sabotage always-pass]");
      return USAGE_EXIT;
    }
    return run(suite, options, stdout, stderr);
  }

  /** Executes {@code suite} with pre-parsed {@code options}. */
  public static int run(Suite suite, RunOptions options, OutputStream stdout, PrintStream stderr) {
    Objects.requireNonNull(suite, "suite must not be null");
    Objects.requireNonNull(options, "options must not be null");
    Objects.requireNonNull(stdout, "stdout must not be null");
    Objects.requireNonNull(stderr, "stderr must not be null");

    try {
      Writer writer = new OutputStreamWriter(stdout, StandardCharsets.UTF_8);
      RunResult result = suite.run(options, writer);
      writer.flush();
      // PrintStream swallows IOExceptions and records them via checkError().
      if (stdout instanceof PrintStream ps && ps.checkError()) {
        return 1;
      }
      return result.summary().exitCode();
    } catch (IOException e) {
      stderr.println("test-bootstrap: failed writing TAP output: " + e.getMessage());
      return 1;
    }
  }
}
