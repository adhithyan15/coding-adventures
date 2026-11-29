package com.codingadventures.testbootstrap.l0;

import com.codingadventures.testbootstrap.tfv.Tfv;
import com.codingadventures.testbootstrap.tfv.TfvRecord;
import java.io.IOException;
import java.io.OutputStream;
import java.io.PrintStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.Objects;

/**
 * Standalone CLI runner replaying all 85 cases of
 * {@code code/specs/fixtures/test-bootstrap-v1/cases.tfv} under the TF01 TAP
 * v14 protocol.
 *
 * <p>Designed to be invoked directly via {@code java -cp gradle-build/classes/java/main
 * com.codingadventures.testbootstrap.l0.SelfCorpusRunner [--seed N] [--sabotage always-pass]}
 * so external checkers like {@code warrant_negctl.py} run immediately without
 * Gradle startup overhead.
 */
public final class SelfCorpusRunner {
  static final String CORPUS_REL_PATH = "code/specs/fixtures/test-bootstrap-v1/cases.tfv";

  private SelfCorpusRunner() {}

  public static void main(String[] args) {
    System.exit(runCli(args, System.out, System.err));
  }

  /**
   * Parses {@code args}, locates {@code cases.tfv} above the current working
   * directory, and executes the self-corpus suite.
   */
  public static int runCli(String[] args, OutputStream stdout, PrintStream stderr) {
    return runCli(args, Path.of("").toAbsolutePath(), stdout, stderr);
  }

  static int runCli(
      String[] args, Path startDir, OutputStream stdout, PrintStream stderr) {
    Objects.requireNonNull(args, "args must not be null");
    Objects.requireNonNull(startDir, "startDir must not be null");
    Objects.requireNonNull(stdout, "stdout must not be null");
    Objects.requireNonNull(stderr, "stderr must not be null");

    final RunOptions options;
    try {
      options = RunOptions.parseArgs(args);
    } catch (IllegalArgumentException e) {
      stderr.println("test-bootstrap: " + e.getMessage());
      stderr.println("usage: SelfCorpusRunner [--seed <u64>] [--sabotage always-pass]");
      return L0Runner.USAGE_EXIT;
    }

    final Path corpusPath;
    try {
      corpusPath = findCorpusPath(startDir);
    } catch (IOException e) {
      stderr.println("test-bootstrap: " + e.getMessage());
      return 1;
    }

    final List<TfvRecord> records;
    try {
      String text = Files.readString(corpusPath, StandardCharsets.UTF_8);
      records = Tfv.parseFile(text);
    } catch (IOException | Tfv.InvalidTfvException e) {
      stderr.println("test-bootstrap: failed loading " + CORPUS_REL_PATH + ": " + e.getMessage());
      return 1;
    }

    Suite suite = SelfCorpus.buildSuite(records);
    return L0Runner.run(suite, options, stdout, stderr);
  }

  /** Walks up from {@code startDir} to locate the committed {@code cases.tfv} fixture. */
  public static Path findCorpusPath(Path startDir) throws IOException {
    Path dir = startDir.toAbsolutePath().normalize();
    while (dir != null) {
      Path candidate = dir.resolve(CORPUS_REL_PATH);
      if (Files.isRegularFile(candidate)) {
        return candidate;
      }
      dir = dir.getParent();
    }
    throw new IOException("could not find " + CORPUS_REL_PATH + " above " + startDir);
  }
}
