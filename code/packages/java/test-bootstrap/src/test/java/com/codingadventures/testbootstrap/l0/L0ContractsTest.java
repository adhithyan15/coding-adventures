package com.codingadventures.testbootstrap.l0;

import com.codingadventures.testbootstrap.support.Cases;
import static com.codingadventures.testbootstrap.support.Assertions.assertEquals;
import static com.codingadventures.testbootstrap.support.Assertions.assertFalse;
import static com.codingadventures.testbootstrap.support.Assertions.assertNotEquals;
import static com.codingadventures.testbootstrap.support.Assertions.assertThrows;
import static com.codingadventures.testbootstrap.support.Assertions.assertTrue;

import com.codingadventures.testbootstrap.prng.SplitMix64;
import com.codingadventures.testbootstrap.tfv.TfvValue;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.io.PrintStream;
import java.io.StringWriter;
import java.io.Writer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;

public class L0ContractsTest {

  void closed15IdVocabulary() {
    assertEquals(6, FailureIds.L0_FAILURE_IDS.size());
    assertEquals(15, FailureIds.REGISTERED_FAILURE_IDS.size());
    for (String id : FailureIds.REGISTERED_FAILURE_IDS) {
      assertTrue(FailureIds.isRegisteredFailureId(id), id);
    }
    for (String bad :
        new String[] {null, "", "unknown", "PANIC", "panic ", "panic\nok 1 - forged", "pаnic"}) {
      assertFalse(FailureIds.isRegisteredFailureId(bad), String.valueOf(bad));
    }
  }

  void verdictCoreMessagesUseTfvNotation() {
    assertEquals(Verdict.PASS, Verdict.deepEqual(TfvValue.of(5), TfvValue.of(5)));
    assertEquals(
        Verdict.fail("not-deep-equal", "expected T, got F"),
        Verdict.deepEqual(TfvValue.FALSE, TfvValue.TRUE));
    assertEquals(Verdict.PASS, Verdict.errorIs("E1", "E1"));
    assertEquals(
        Verdict.fail("no-error", "expected error \"E1\", none raised"),
        Verdict.errorIs(null, "E1"));
    assertEquals(
        Verdict.fail("wrong-error", "expected error \"E1\", got \"E2\\n\\\"\\\\\\r\\t\""),
        Verdict.errorIs("E2\n\"\\\r\t", "E1"));
  }

  void cliArgumentParsing() {
    assertEquals(RunOptions.defaults(), RunOptions.parseArgs());
    assertEquals(
        new RunOptions(-1L, true),
        RunOptions.parseArgs(
            "--seed", "007", "--seed", "18446744073709551615", "--nocapture", "--sabotage", "always-pass"));

    String[][] bad = {
      {"--seed"},
      {"--seed", ""},
      {"--seed", "+1"},
      {"--seed", "-1"},
      {"--seed", "18446744073709551616"},
      {"--sabotage"},
      {"--sabotage", "always-fail"},
      {"--exact"},
    };
    for (String[] args : bad) {
      assertThrows(IllegalArgumentException.class, () -> RunOptions.parseArgs(args));
    }
  }

  void emptySuitePassesWithPlanZero() throws IOException {
    Suite suite = new Suite();
    StringWriter out = new StringWriter();
    RunResult result = suite.run(out);
    assertEquals(0, result.summary().exitCode());
    assertEquals(List.of(), result.outcomes());
    assertEquals("TAP version 14\n# tf-lane: java\n# tf-seed: 0\n1..0\n", out.toString());
  }

  void planIsWrittenAndFlushedBeforeFirstTestExecutes() throws IOException {
    Suite suite = new Suite();
    StringBuilder captured = new StringBuilder();
    AtomicBoolean flushedBeforeBody = new AtomicBoolean(false);
    AtomicBoolean bodySawPlan = new AtomicBoolean(false);

    Writer trackingWriter =
        new Writer() {
          boolean flushed = false;

          @Override
          public void write(char[] cbuf, int off, int len) {
            captured.append(cbuf, off, len);
          }

          @Override
          public void flush() {
            if (captured.toString().contains("1..1\n")) {
              flushed = true;
            }
          }

          @Override
          public void close() {}
        };

    suite.add(
        "first",
        ctx -> {
          bodySawPlan.set(captured.toString().endsWith("1..1\n"));
          // Verify flush() ran on the plan line before body ran by checking via RunResult too.
          return Verdict.PASS;
        });

    // Wrap writer to detect flush specifically when only the plan has been written.
    StringBuilder trace = new StringBuilder();
    Writer strictTracker =
        new Writer() {
          @Override
          public void write(char[] cbuf, int off, int len) {
            trace.append(cbuf, off, len);
          }

          @Override
          public void flush() {
            if (trace.toString().equals("TAP version 14\n# tf-lane: java\n# tf-seed: 0\n1..1\n")) {
              flushedBeforeBody.set(true);
            }
          }

          @Override
          public void close() {}
        };

    suite.run(RunOptions.defaults(), strictTracker);
    assertTrue(flushedBeforeBody.get());

    // Also run with trackingWriter to cover bodySawPlan
    Suite s2 = new Suite();
    s2.add(
        "first",
        ctx -> {
          bodySawPlan.set(captured.toString().endsWith("1..1\n"));
          return Verdict.PASS;
        });
    s2.run(RunOptions.defaults(), trackingWriter);
    assertTrue(bodySawPlan.get());
  }

  void invalidAndDuplicateIdsBailOutBeforeAnyTestRuns() throws IOException {
    AtomicBoolean executed = new AtomicBoolean(false);
    Suite badId = new Suite();
    badId.add("", ctx -> {
      executed.set(true);
      return Verdict.PASS;
    });
    badId.add("bad id", ctx -> Verdict.PASS);
    badId.add(null, ctx -> Verdict.PASS);

    StringWriter out = new StringWriter();
    RunResult res = badId.run(out);
    assertTrue(res.summary().bailed());
    assertEquals(1, res.summary().exitCode());
    assertFalse(executed.get());
    assertTrue(out.toString().contains("Bail out! invalid test id"));

    Suite dup = new Suite();
    dup.add("same", ctx -> Verdict.PASS);
    dup.add("same", ctx -> Verdict.PASS);
    assertEquals(1, dup.size());
    StringWriter dupOut = new StringWriter();
    RunResult dupRes = dup.run(dupOut);
    assertTrue(dupRes.summary().bailed());
    assertTrue(dupOut.toString().contains("Bail out! duplicate test id"));
  }

  void panicContainmentDoesNotLeakExceptionMessageIntoTap() throws IOException {
    Suite suite = new Suite();
    suite.add(
        "boom",
        ctx -> {
          throw new IllegalStateException("SECRET_WITNESS_12345");
        });
    StringWriter out = new StringWriter();
    RunResult res = suite.run(out);
    assertEquals(1, res.summary().failed());
    assertEquals(1, res.summary().exitCode());
    String tap = out.toString();
    assertFalse(tap.contains("SECRET_WITNESS_12345"));
    assertTrue(tap.contains("  failure_id: \"panic\"\n"));
    assertTrue(tap.contains("  message: \"the test panicked\"\n"));
  }

  void unregisteredFailureIdBailsOutAtSerializationBoundary() throws IOException {
    Suite suite = new Suite();
    AtomicInteger ran = new AtomicInteger(0);
    // Register in order that makes execution deterministic via seed=0
    suite.add(
        "01-pass",
        ctx -> {
          ran.incrementAndGet();
          return Verdict.PASS;
        });
    suite.add(
        "02-bad-id",
        ctx -> {
          ran.incrementAndGet();
          return Verdict.fail("forged-secret-id", "secret-diagnostic");
        });
    suite.add(
        "03-after-bail",
        ctx -> {
          ran.incrementAndGet();
          return Verdict.PASS;
        });

    // Pick a seed where 01-pass runs before 02-bad-id and 03-after-bail runs after 02-bad-id.
    long chosenSeed = 0L;
    for (long s = 0; s < 100; s++) {
      List<String> order = SplitMix64.shuffleOrder(s, List.of("01-pass", "02-bad-id", "03-after-bail"));
      if (order.equals(List.of("01-pass", "02-bad-id", "03-after-bail"))) {
        chosenSeed = s;
        break;
      }
    }

    StringWriter out = new StringWriter();
    RunResult res = suite.run(new RunOptions(chosenSeed, false), out);
    assertEquals(2, ran.get(), "third test must not run after bail-out");
    assertTrue(res.summary().bailed());
    assertEquals(1, res.summary().passed());
    assertEquals(0, res.summary().failed(), "malformed verdict must not count as failed");
    assertEquals(1, res.summary().exitCode());
    String tap = out.toString();
    assertTrue(tap.contains("ok 1 - 01-pass\n"));
    assertTrue(tap.contains("Bail out! invalid failure id\n"));
    assertFalse(tap.contains("not ok 2"));
    assertFalse(tap.contains("forged-secret-id"));
    assertFalse(tap.contains("secret-diagnostic"));

    // Returning null verdict also triggers boundary bail-out.
    Suite nullVerdict = new Suite();
    nullVerdict.add("only", ctx -> null);
    StringWriter nullOut = new StringWriter();
    RunResult nullRes = nullVerdict.run(nullOut);
    assertTrue(nullRes.summary().bailed());
    assertTrue(nullOut.toString().contains("Bail out! invalid failure id\n"));
  }

  void yamlQuotingNeutralisesControlAndLineBreakingChars() throws IOException {
    StringBuilder hostile = new StringBuilder();
    for (int cp = 0; cp <= 0x20; cp++) {
      hostile.appendCodePoint(cp);
    }
    hostile.append("ok 99 - forged\nnot ok 100 - forged\r\n");
    hostile.append('\u007f').append('\u0085').append('\u2028').append('\u2029').append('\ufeff');
    hostile.append("\"\\");

    Suite suite = new Suite();
    suite.add("hostile", ctx -> Verdict.fail("not-deep-equal", hostile.toString()));
    StringWriter out = new StringWriter();
    suite.run(out);

    List<String> lines = List.of(out.toString().split("\n", -1));
    assertEquals("not ok 1 - hostile", lines.get(4));
    assertEquals("  ---", lines.get(5));
    assertEquals("  failure_id: \"not-deep-equal\"", lines.get(6));
    assertTrue(lines.get(7).startsWith("  message: \""));
    assertEquals("  ...", lines.get(8));
    // Verify no forged test point line escaped at column 0
    for (String line : lines) {
      assertFalse(line.startsWith("ok 99"));
      assertFalse(line.startsWith("not ok 100"));
    }
  }

  void subSeedIsolationAcrossRunsAndOrderings() throws IOException {
    Suite a = new Suite();
    List<Long> seedsA = new ArrayList<>();
    a.add(
        "alpha",
        ctx -> {
          seedsA.add(ctx.seed());
          assertFalse(ctx.isSabotage());
          return Verdict.PASS;
        });
    a.add("beta", ctx -> Verdict.PASS);
    a.run(new RunOptions(42L, false), new StringWriter());

    Suite b = new Suite();
    List<Long> seedsB = new ArrayList<>();
    b.add("gamma", ctx -> Verdict.PASS);
    b.add(
        "alpha",
        ctx -> {
          seedsB.add(ctx.seed());
          return Verdict.PASS;
        });
    b.run(new RunOptions(42L, false), new StringWriter());

    assertEquals(seedsA, seedsB);
    assertNotEquals(0L, seedsA.get(0));
  }

  void l0RunnerExitCodesAndIoErrorPropagation() {
    Suite passing = new Suite();
    passing.add("p", ctx -> Verdict.PASS);
    ByteArrayOutputStream out = new ByteArrayOutputStream();
    ByteArrayOutputStream err = new ByteArrayOutputStream();
    assertEquals(0, L0Runner.runMain(passing, new String[0], out, new PrintStream(err)));
    assertTrue(out.toString(StandardCharsets.UTF_8).contains("ok 1 - p"));

    // Usage error -> exit 2 and empty stdout
    ByteArrayOutputStream badOut = new ByteArrayOutputStream();
    ByteArrayOutputStream badErr = new ByteArrayOutputStream();
    assertEquals(
        2, L0Runner.runMain(passing, new String[] {"--bogus"}, badOut, new PrintStream(badErr)));
    assertEquals(0, badOut.size());
    assertTrue(badErr.toString(StandardCharsets.UTF_8).contains("usage:"));

    // Broken OutputStream -> exit 1
    OutputStream failingStream =
        new OutputStream() {
          @Override
          public void write(int b) throws IOException {
            throw new IOException("broken pipe");
          }
        };
    ByteArrayOutputStream ioErr = new ByteArrayOutputStream();
    assertEquals(1, L0Runner.runMain(passing, new String[0], failingStream, new PrintStream(ioErr)));
    assertTrue(ioErr.toString(StandardCharsets.UTF_8).contains("broken pipe"));

    // Failing PrintStream (checkError() == true) -> exit 1
    PrintStream failingPs =
        new PrintStream(failingStream) {
          @Override
          public boolean checkError() {
            return true;
          }
        };
    assertEquals(1, L0Runner.runMain(passing, new String[0], failingPs, new PrintStream(ioErr)));
  }

  /**
   * Registers every case of this class on the L0 suite, one per former JUnit
   * {@code @Test}; the id is {@code L0ContractsTest.<method>}. Each case gets a fresh
   * instance, matching JUnit's per-method lifecycle.
   */
  public static void register(Cases cases) {
    cases.add("L0ContractsTest.closed15IdVocabulary", () -> new L0ContractsTest().closed15IdVocabulary());
    cases.add("L0ContractsTest.verdictCoreMessagesUseTfvNotation", () -> new L0ContractsTest().verdictCoreMessagesUseTfvNotation());
    cases.add("L0ContractsTest.cliArgumentParsing", () -> new L0ContractsTest().cliArgumentParsing());
    cases.add("L0ContractsTest.emptySuitePassesWithPlanZero", () -> new L0ContractsTest().emptySuitePassesWithPlanZero());
    cases.add("L0ContractsTest.planIsWrittenAndFlushedBeforeFirstTestExecutes", () -> new L0ContractsTest().planIsWrittenAndFlushedBeforeFirstTestExecutes());
    cases.add("L0ContractsTest.invalidAndDuplicateIdsBailOutBeforeAnyTestRuns", () -> new L0ContractsTest().invalidAndDuplicateIdsBailOutBeforeAnyTestRuns());
    cases.add("L0ContractsTest.panicContainmentDoesNotLeakExceptionMessageIntoTap", () -> new L0ContractsTest().panicContainmentDoesNotLeakExceptionMessageIntoTap());
    cases.add("L0ContractsTest.unregisteredFailureIdBailsOutAtSerializationBoundary", () -> new L0ContractsTest().unregisteredFailureIdBailsOutAtSerializationBoundary());
    cases.add("L0ContractsTest.yamlQuotingNeutralisesControlAndLineBreakingChars", () -> new L0ContractsTest().yamlQuotingNeutralisesControlAndLineBreakingChars());
    cases.add("L0ContractsTest.subSeedIsolationAcrossRunsAndOrderings", () -> new L0ContractsTest().subSeedIsolationAcrossRunsAndOrderings());
    cases.add("L0ContractsTest.l0RunnerExitCodesAndIoErrorPropagation", () -> new L0ContractsTest().l0RunnerExitCodesAndIoErrorPropagation());
  }
}
