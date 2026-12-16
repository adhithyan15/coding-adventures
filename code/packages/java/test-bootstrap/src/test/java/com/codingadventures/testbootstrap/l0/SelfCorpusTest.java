package com.codingadventures.testbootstrap.l0;

import com.codingadventures.testbootstrap.support.Cases;
import static com.codingadventures.testbootstrap.support.Assertions.assertEquals;
import static com.codingadventures.testbootstrap.support.Assertions.assertFalse;
import static com.codingadventures.testbootstrap.support.Assertions.assertThrows;
import static com.codingadventures.testbootstrap.support.Assertions.assertTrue;

import com.codingadventures.testbootstrap.tfv.Tfv;
import com.codingadventures.testbootstrap.tfv.TfvRecord;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.PrintStream;
import java.io.StringWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.HashSet;
import java.util.List;
import java.util.Set;

public class SelfCorpusTest {

  private static List<TfvRecord> loadCorpus() throws IOException {
    Path path = SelfCorpusRunner.findCorpusPath(Path.of(""));
    String text = Files.readString(path, StandardCharsets.UTF_8);
    return Tfv.parseFile(text);
  }

  void replaysAll85CasesAndPasses() throws IOException {
    List<TfvRecord> records = loadCorpus();
    assertEquals(85, records.size());
    Suite suite = SelfCorpus.buildSuite(records);
    StringWriter out = new StringWriter();
    RunResult result = suite.run(RunOptions.defaults(), out);
    assertFalse(result.summary().bailed());
    assertEquals(85, result.summary().passed());
    assertEquals(0, result.summary().failed());
    assertEquals(0, result.summary().exitCode());
  }

  void sabotageAlwaysPassFailsExactlyExpectedFailCoreCases() throws IOException {
    List<TfvRecord> records = loadCorpus();
    Set<String> expectedFailedIds = new HashSet<>();
    for (TfvRecord r : records) {
      String op = r.field("op").orElseThrow().asText().orElseThrow();
      if ("deep_equal".equals(op) || "error_is".equals(op)) {
        String verdict = r.field("verdict").orElseThrow().asText().orElseThrow();
        if ("fail".equals(verdict)) {
          expectedFailedIds.add(r.id());
        }
      }
    }
    assertFalse(expectedFailedIds.isEmpty());

    Suite suite = SelfCorpus.buildSuite(records);
    StringWriter out = new StringWriter();
    RunResult result = suite.run(new RunOptions(0L, true), out);
    assertFalse(result.summary().bailed());
    assertEquals(1, result.summary().exitCode());

    Set<String> actualFailedIds = new HashSet<>();
    for (Outcome o : result.outcomes()) {
      if (!o.passed()) {
        actualFailedIds.add(o.id());
        Verdict.Fail fail = (Verdict.Fail) o.verdict();
        assertEquals(FailureIds.CORPUS_MISMATCH, fail.failureId());
      }
    }
    assertEquals(expectedFailedIds, actualFailedIds);
  }

  void malformedCorpusRecordsReportCorpusMalformed() throws IOException {
    String malformedTfv =
        """
        tfv 1
        bad/no-op R0
        bad/unknown-op R1 Kop S78
        bad/error-is-raised-int R3 Kop S6572726f725f6973 Kraised I1 Kexpected S61
        bad/deep-equal-bad-verdict R4 Kop S646565705f657175616c Kactual N Kexpected N Kverdict S6d61796265
        bad/missing-field R2 Kop S6661696c7572655f69645f76616c6964 Kinput S61
        bad/wrong-bool R3 Kop S6661696c7572655f69645f76616c6964 Kinput S61 Kvalid I1
        bad/wrong-u64 R3 Kop S73706c69746d69783634 Kseed S61 Koutputs L0
        bad/wrong-bytes R3 Kop S666e7631613634 Kinput S61 Khash I0
        bad/wrong-list R4 Kop S73687566666c65 Kseed I0 Kids S61 Korder L0
        bad/wrong-u64-item R3 Kop S73706c69746d69783634 Kseed I0 Koutputs L1 S61
        bad/wrong-text-item R4 Kop S73687566666c65 Kseed I0 Kids L1 I1 Korder L0
        """;
    Suite suite = SelfCorpus.buildSuite(Tfv.parseFile(malformedTfv));
    StringWriter out = new StringWriter();
    RunResult res = suite.run(RunOptions.defaults(), out);
    assertEquals(0, res.summary().passed());
    assertEquals(11, res.summary().failed());
    for (Outcome o : res.outcomes()) {
      Verdict.Fail f = (Verdict.Fail) o.verdict();
      assertEquals(FailureIds.CORPUS_MALFORMED, f.failureId());
    }

    // Passing deep_equal/error_is with fail expectation against pass core, and vice versa
    String mismatchTfv =
        """
        tfv 1
        m/expected-fail-got-pass R5 Kop S646565705f657175616c Kactual I1 Kexpected I1 Kverdict S6661696c Kfailure_id S6e6f742d646565702d657175616c
        m/expected-pass-got-fail R4 Kop S646565705f657175616c Kactual I1 Kexpected I2 Kverdict S70617373
        """;
    Suite mismatchSuite = SelfCorpus.buildSuite(Tfv.parseFile(mismatchTfv));
    RunResult mismatchRes = mismatchSuite.run(RunOptions.defaults(), new StringWriter());
    assertEquals(2, mismatchRes.summary().failed());
    for (Outcome o : mismatchRes.outcomes()) {
      assertEquals(FailureIds.CORPUS_MISMATCH, ((Verdict.Fail) o.verdict()).failureId());
    }
  }

  void selfCorpusRunnerCliWorksNormalSabotageAndErrors(Path tempDir) throws IOException {
    ByteArrayOutputStream out = new ByteArrayOutputStream();
    ByteArrayOutputStream err = new ByteArrayOutputStream();
    assertEquals(0, SelfCorpusRunner.runCli(new String[0], out, new PrintStream(err)));
    String tap = out.toString(StandardCharsets.UTF_8);
    assertTrue(tap.contains("1..85\n"));

    ByteArrayOutputStream sabOut = new ByteArrayOutputStream();
    ByteArrayOutputStream sabErr = new ByteArrayOutputStream();
    assertEquals(
        1,
        SelfCorpusRunner.runCli(
            new String[] {"--sabotage", "always-pass"}, sabOut, new PrintStream(sabErr)));
    assertTrue(sabOut.toString(StandardCharsets.UTF_8).contains("not ok "));

    ByteArrayOutputStream badOut = new ByteArrayOutputStream();
    ByteArrayOutputStream badErr = new ByteArrayOutputStream();
    assertEquals(
        2, SelfCorpusRunner.runCli(new String[] {"--bad-flag"}, badOut, new PrintStream(badErr)));
    assertEquals(0, badOut.size());

    // Missing corpus above tempDir -> exit 1
    ByteArrayOutputStream missingErr = new ByteArrayOutputStream();
    assertEquals(
        1,
        SelfCorpusRunner.runCli(
            new String[0], tempDir, new ByteArrayOutputStream(), new PrintStream(missingErr)));
    assertThrows(IOException.class, () -> SelfCorpusRunner.findCorpusPath(tempDir));

    // Malformed corpus file inside tempDir -> exit 1
    Path fakeCorpus = tempDir.resolve(SelfCorpusRunner.CORPUS_REL_PATH);
    Files.createDirectories(fakeCorpus.getParent());
    Files.writeString(fakeCorpus, "not tfv\n", StandardCharsets.UTF_8);
    ByteArrayOutputStream parseErr = new ByteArrayOutputStream();
    assertEquals(
        1,
        SelfCorpusRunner.runCli(
            new String[0], tempDir, new ByteArrayOutputStream(), new PrintStream(parseErr)));
    assertTrue(parseErr.toString(StandardCharsets.UTF_8).contains("failed loading"));
  }

  /**
   * Registers every case of this class on the L0 suite, one per former JUnit
   * {@code @Test}; the id is {@code SelfCorpusTest.<method>}. Each case gets a fresh
   * instance, matching JUnit's per-method lifecycle.
   */
  public static void register(Cases cases) {
    cases.add("SelfCorpusTest.replaysAll85CasesAndPasses", () -> new SelfCorpusTest().replaysAll85CasesAndPasses());
    cases.add("SelfCorpusTest.sabotageAlwaysPassFailsExactlyExpectedFailCoreCases", () -> new SelfCorpusTest().sabotageAlwaysPassFailsExactlyExpectedFailCoreCases());
    cases.add("SelfCorpusTest.malformedCorpusRecordsReportCorpusMalformed", () -> new SelfCorpusTest().malformedCorpusRecordsReportCorpusMalformed());
    cases.addWithTempDir("SelfCorpusTest.selfCorpusRunnerCliWorksNormalSabotageAndErrors", dir -> new SelfCorpusTest().selfCorpusRunnerCliWorksNormalSabotageAndErrors(dir));
  }
}
