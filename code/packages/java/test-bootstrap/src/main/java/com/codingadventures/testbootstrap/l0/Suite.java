package com.codingadventures.testbootstrap.l0;

import com.codingadventures.testbootstrap.prng.SplitMix64;
import java.io.IOException;
import java.io.Writer;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.function.Function;

/**
 * A set of uniquely named L0 tests executed under the TF01 section 5 run
 * protocol.
 *
 * <pre>
 *   ids ──sort by UTF-8 bytes──► shuffle with SplitMix64(runSeed) ──► run each:
 *       Ctx(subSeed(runSeed, id), sabotage) -> body -> Verdict
 *       escaping Throwable -> Fail("panic", "the test panicked")
 *   ──► TAP v14 stream with upfront flushed 1..N plan and closed failure-ID check
 * </pre>
 */
public final class Suite {
  /** The lane identifier emitted in {@code # tf-lane:}. */
  public static final String LANE = "java";

  private final Map<String, Function<Ctx, Verdict>> tests = new LinkedHashMap<>();
  private final List<String> problems = new ArrayList<>();

  /**
   * Registers a test named {@code id}. IDs must be non-empty and match
   * {@code [A-Za-z0-9._/-]+}, with no duplicates; invalid or duplicate IDs
   * cause the suite to emit {@code Bail out!} before any test executes.
   */
  public void add(String id, Function<Ctx, Verdict> body) {
    Objects.requireNonNull(body, "test body must not be null");
    if (!isValidTestId(id)) {
      problems.add("invalid test id " + yamlQuote(id == null ? "<null>" : id));
      return;
    }
    if (tests.containsKey(id)) {
      problems.add("duplicate test id " + yamlQuote(id));
      return;
    }
    tests.put(id, body);
  }

  /** Number of validly registered tests in this suite. */
  public int size() {
    return tests.size();
  }

  /** Executes the suite with default options ({@code seed=0, sabotage=false}). */
  public RunResult run(Writer out) throws IOException {
    return run(RunOptions.defaults(), out);
  }

  /**
   * Executes the suite in deterministic shuffled order, streaming TAP v14 to
   * {@code out} and flushing the {@code 1..N} plan before running any test.
   */
  public RunResult run(RunOptions options, Writer out) throws IOException {
    Objects.requireNonNull(options, "options must not be null");
    Objects.requireNonNull(out, "out must not be null");

    out.write("TAP version 14\n");
    out.write("# tf-lane: " + LANE + "\n");
    out.write("# tf-seed: " + Long.toUnsignedString(options.seed()) + "\n");

    if (!problems.isEmpty()) {
      out.write("Bail out! " + String.join("; ", problems) + "\n");
      out.flush();
      return new RunResult(new Summary(0, 0, true), List.of());
    }

    List<String> order = SplitMix64.shuffleOrder(options.seed(), List.copyOf(tests.keySet()));
    // Flush the plan before running any test so a mid-run crash or exit leaves
    // 1..N on the wire for supervisors (TF01 section 6, 8.3 item 4).
    out.write("1.." + order.size() + "\n");
    out.flush();

    List<Outcome> outcomes = new ArrayList<>(order.size());
    int passed = 0;
    int failed = 0;

    for (int i = 0; i < order.size(); i++) {
      int number = i + 1;
      String id = order.get(i);
      Function<Ctx, Verdict> body = tests.get(id);
      Ctx ctx = new Ctx(SplitMix64.subSeed(options.seed(), id), options.sabotage());

      Verdict verdict;
      try {
        verdict = body.apply(ctx);
      } catch (Throwable t) {
        // Never copy escaping exception messages into TAP (VER00 §7.3, TF01 §5.2).
        verdict = Verdict.fail(FailureIds.PANIC, "the test panicked");
      }

      if (verdict instanceof Verdict.Pass) {
        outcomes.add(new Outcome(id, verdict));
        passed++;
        out.write("ok " + number + " - " + id + "\n");
        out.flush();
      } else {
        String failureId = verdict instanceof Verdict.Fail f ? f.failureId() : null;
        String message = verdict instanceof Verdict.Fail f ? f.message() : null;
        // Validate the closed failure-ID vocabulary at the serialisation boundary
        // before emitting `not ok` or YAML diagnostics (TF01 section 5.3).
        if (!FailureIds.isRegisteredFailureId(failureId)) {
          out.write("Bail out! invalid failure id\n");
          out.flush();
          return new RunResult(new Summary(passed, failed, true), outcomes);
        }
        outcomes.add(new Outcome(id, verdict));
        failed++;
        out.write("not ok " + number + " - " + id + "\n");
        out.write("  ---\n");
        out.write("  failure_id: " + yamlQuote(failureId) + "\n");
        out.write("  message: " + yamlQuote(message == null ? "" : message) + "\n");
        out.write("  ...\n");
        out.flush();
      }
    }

    return new RunResult(new Summary(passed, failed, false), outcomes);
  }

  /** True iff {@code id} is non-empty and matches {@code [A-Za-z0-9._/-]+}. */
  public static boolean isValidTestId(String id) {
    if (id == null || id.isEmpty()) {
      return false;
    }
    for (int i = 0; i < id.length(); i++) {
      char c = id.charAt(i);
      boolean ok =
          (c >= 'a' && c <= 'z')
              || (c >= 'A' && c <= 'Z')
              || (c >= '0' && c <= '9')
              || c == '.'
              || c == '_'
              || c == '/'
              || c == '-';
      if (!ok) {
        return false;
      }
    }
    return true;
  }

  /**
   * Formats {@code text} as a YAML double-quoted scalar, escaping quotes,
   * backslashes, and every control or line-breaking code point so a message can
   * never close a YAML diagnostic block or forge a TAP line.
   */
  public static String yamlQuote(String text) {
    Objects.requireNonNull(text, "text must not be null");
    StringBuilder out = new StringBuilder(text.length() + 2);
    out.append('"');
    for (int i = 0; i < text.length(); ) {
      int cp = text.codePointAt(i);
      i += Character.charCount(cp);
      switch (cp) {
        case '"' -> out.append("\\\"");
        case '\\' -> out.append("\\\\");
        case '\n' -> out.append("\\n");
        case '\t' -> out.append("\\t");
        case '\r' -> out.append("\\r");
        default -> {
          if (Character.isISOControl(cp) || cp == 0x2028 || cp == 0x2029 || cp == 0xFEFF) {
            out.append(String.format("\\u%04x", cp));
          } else {
            out.appendCodePoint(cp);
          }
        }
      }
    }
    out.append('"');
    return out.toString();
  }
}
