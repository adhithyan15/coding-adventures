package com.codingadventures.testbootstrap;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.RunOptions;
import com.codingadventures.testbootstrap.l0.RunResult;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.support.Assertions;
import com.codingadventures.testbootstrap.support.Cases;
import com.codingadventures.testbootstrap.corpusjson.StrictJsonTest;
import com.codingadventures.testbootstrap.corpusjson.ValuesTest;
import com.codingadventures.testbootstrap.fuzz.BitmapSignatureTest;
import com.codingadventures.testbootstrap.fuzz.FuzzCorpusConformanceTest;
import com.codingadventures.testbootstrap.fuzz.FuzzEngineTest;
import com.codingadventures.testbootstrap.fuzz.MutateTest;
import com.codingadventures.testbootstrap.fuzz.ReferenceVectorsTest;
import com.codingadventures.testbootstrap.l0.ExpectTest;
import com.codingadventures.testbootstrap.l0.L0ContractsTest;
import com.codingadventures.testbootstrap.l0.SelfCorpusTest;
import com.codingadventures.testbootstrap.pbt.CorpusConformanceTest;
import com.codingadventures.testbootstrap.pbt.EngineTest;
import com.codingadventures.testbootstrap.pbt.RunnerTest;
import com.codingadventures.testbootstrap.pbt.SecurityTest;
import com.codingadventures.testbootstrap.pbt.ShrinkBudgetTest;
import com.codingadventures.testbootstrap.prng.SplitMix64Test;
import com.codingadventures.testbootstrap.tfv.TfvTest;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.io.PrintStream;
import java.io.StringWriter;
import java.nio.charset.StandardCharsets;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Entry point of test-bootstrap's own unit tests (self-hosting).
 *
 * <p>test-bootstrap used to be tested with JUnit. It is now tested by the very
 * runner it ships: every former {@code @Test} method is registered as an L0
 * case (id {@code Class.method}) on one {@link Suite} and the process exits
 * with {@link L0Runner#runMain}'s status, exactly as consumer packages do.
 *
 * <h2>Why a self-test needs a guard that is not the runner</h2>
 *
 * <p>A runner that tests itself can fail silently in a way no consumer suite
 * can: if the runner had a bug that dropped cases, or reported every case as
 * {@code ok}, this suite would still "pass". The suites exercising the runner's
 * failure paths run on that same runner, so they cannot be trusted on their
 * own. Before exiting 0 this class therefore applies two checks that use
 * neither {@code Expect} nor the verdict plumbing under test, only plain Java
 * and its own text parsing of the TAP stream:
 *
 * <ol>
 *   <li><b>Count check.</b> The number of cases registered must equal both the
 *       {@code 1..N} plan and the number of {@code ok}/{@code not ok} lines the
 *       runner actually wrote. A runner that skips or swallows cases is caught.
 *   <li><b>Canary.</b> Before the real run, a throw-away nested suite holding one
 *       deliberately failing case (and one throwing one, and one passing one) is
 *       run. The runner must report the failing cases as {@code not ok} (with
 *       exit status 1) and the passing case as {@code ok}. A runner that can no
 *       longer report failure is caught, and the process exits non-zero before a
 *       single real case is trusted.
 * </ol>
 *
 * <p>Independently of this class, the package BUILD also runs the external
 * {@code warrant_negctl.py --sabotage always-pass} checker and the cross-language
 * conformance script, which sit outside the JVM entirely.
 *
 * <pre>
 *   canary suite --run--&gt; must contain "not ok" and exit 1      (else exit 3)
 *   real suite   --run--&gt; TAP tee'd to stdout and captured
 *   captured TAP --parse--&gt; plan == ok lines + not ok lines == registered   (else exit 4)
 * </pre>
 */
public final class SelfTest {
  /** Exit status when the failing-case canary was not reported as a failure. */
  static final int CANARY_EXIT = 3;

  /** Exit status when the executed case count differs from the registered count. */
  static final int COUNT_EXIT = 4;

  /**
   * The number of cases this suite must register. Pinned so that dropping a
   * {@code X.register(cases)} call or a single {@code cases.add} line fails
   * the build instead of passing with a smaller but self-consistent count.
   * Change it in the same commit that adds or removes a case.
   */
  static final int EXPECTED_CASES = 263;

  private static final Pattern PLAN = Pattern.compile("^1\\.\\.(\\d+)$", Pattern.MULTILINE);
  private static final Pattern RESULT =
      Pattern.compile("^(not ok|ok) \\d+ - (\\S+)$", Pattern.MULTILINE);

  private SelfTest() {}

  public static void main(String[] args) {
    System.exit(run(args));
  }

  /** Runs the canary and then the real suite; returns the process exit status. */
  static int run(String[] args) {
    if (!canaryOk()) {
      System.err.println("SELFTEST: canary failed: the runner did not report a failing case as a failure");
      return CANARY_EXIT;
    }

    Suite suite = new Suite();
    Cases cases = new Cases(suite);
    register(cases);
    int registered = cases.count();
    if (registered != EXPECTED_CASES) {
      System.err.println(
          "SELFTEST: " + registered + " cases registered, expected " + EXPECTED_CASES);
      return COUNT_EXIT;
    }
    if (suite.size() != registered) {
      System.err.println(
          "SELFTEST: " + registered + " cases registered but the suite accepted " + suite.size() + " (duplicate id?)");
      return COUNT_EXIT;
    }

    ByteArrayOutputStream captured = new ByteArrayOutputStream();
    int status = L0Runner.runMain(suite, args, tee(System.out, captured), System.err);
    if (status != 0) {
      return status;
    }

    String tap = captured.toString(StandardCharsets.UTF_8);
    Matcher plan = PLAN.matcher(tap);
    int planned = plan.find() ? Integer.parseInt(plan.group(1)) : -1;
    int ok = 0;
    int notOk = 0;
    Matcher line = RESULT.matcher(tap);
    while (line.find()) {
      if (line.group(1).equals("ok")) {
        ok++;
      } else {
        notOk++;
      }
    }
    if (planned != registered || ok + notOk != registered || notOk != 0) {
      System.err.println(
          "SELFTEST: registered="
              + registered
              + " planned="
              + planned
              + " ok="
              + ok
              + " not-ok="
              + notOk);
      return COUNT_EXIT;
    }
    System.err.println("SELFTEST: " + registered + " cases registered, planned and reported");
    return 0;
  }

  /** Registers every test class. */
  static void register(Cases cases) {
    StrictJsonTest.register(cases);
    ValuesTest.register(cases);
    BitmapSignatureTest.register(cases);
    FuzzCorpusConformanceTest.register(cases);
    FuzzEngineTest.register(cases);
    MutateTest.register(cases);
    ReferenceVectorsTest.register(cases);
    ExpectTest.register(cases);
    L0ContractsTest.register(cases);
    SelfCorpusTest.register(cases);
    CorpusConformanceTest.register(cases);
    EngineTest.register(cases);
    RunnerTest.register(cases);
    SecurityTest.register(cases);
    ShrinkBudgetTest.register(cases);
    SplitMix64Test.register(cases);
    TfvTest.register(cases);
  }

  /**
   * Runs a nested suite with known-bad cases and checks the runner's reaction
   * by parsing its raw TAP text, never by trusting a {@code Verdict} value.
   */
  static boolean canaryOk() {
    Suite nested = new Suite();
    Cases cases = new Cases(nested);
    cases.add("canary/passes", () -> Assertions.assertEquals(2, 1 + 1));
    cases.add("canary/must-fail", () -> Assertions.assertEquals(1, 2, "deliberate canary failure"));
    cases.add(
        "canary/must-panic",
        () -> {
          throw new IllegalStateException("deliberate canary panic");
        });

    StringWriter tap = new StringWriter();
    RunResult result;
    try {
      result = nested.run(RunOptions.defaults(), tap);
    } catch (IOException e) {
      return false;
    }
    String text = tap.toString();
    boolean passesReported = Pattern.compile("^ok \\d+ - canary/passes$", Pattern.MULTILINE).matcher(text).find();
    boolean failReported =
        Pattern.compile("^not ok \\d+ - canary/must-fail$", Pattern.MULTILINE).matcher(text).find();
    boolean panicReported =
        Pattern.compile("^not ok \\d+ - canary/must-panic$", Pattern.MULTILINE).matcher(text).find();

    // The process-level entry point must also turn those failures into exit 1.
    OutputStream sink = OutputStream.nullOutputStream();
    int exit = L0Runner.runMain(nested, new String[0], sink, new PrintStream(sink));

    return passesReported
        && failReported
        && panicReported
        && result.summary().failed() == 2
        && result.summary().passed() == 1
        && exit == 1;
  }

  /** An output stream that writes every byte to both {@code a} and {@code b}. */
  private static OutputStream tee(OutputStream a, OutputStream b) {
    return new OutputStream() {
      @Override
      public void write(int v) throws IOException {
        a.write(v);
        b.write(v);
      }

      @Override
      public void write(byte[] buf, int off, int len) throws IOException {
        a.write(buf, off, len);
        b.write(buf, off, len);
      }

      @Override
      public void flush() throws IOException {
        a.flush();
        b.flush();
      }
    };
  }
}
