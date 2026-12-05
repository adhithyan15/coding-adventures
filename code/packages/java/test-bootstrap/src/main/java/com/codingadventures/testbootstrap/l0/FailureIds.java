package com.codingadventures.testbootstrap.l0;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Set;

/**
 * The closed TF01 section 5.3 failure vocabulary.
 *
 * <p>Only registered failure IDs may be emitted in TAP {@code failure_id:}
 * diagnostics. L0 defines six core/runner IDs, and the full protocol
 * vocabulary adds the four Level 2 PBT IDs (VER05) and five Level 2 fuzz IDs
 * (VER06), making fifteen registered IDs in total.
 *
 * <pre>
 *   L0   (6): not-deep-equal, no-error, wrong-error, panic, corpus-mismatch, corpus-malformed
 *   PBT  (4): property-counterexample, property-exhausted, property-timeout, property-panic
 *   Fuzz (5): fuzz-crash, fuzz-timeout, fuzz-oom, fuzz-leak, fuzz-panic
 * </pre>
 */
public final class FailureIds {
  private FailureIds() {}

  public static final String NOT_DEEP_EQUAL = "not-deep-equal";
  public static final String NO_ERROR = "no-error";
  public static final String WRONG_ERROR = "wrong-error";
  public static final String PANIC = "panic";
  public static final String CORPUS_MISMATCH = "corpus-mismatch";
  public static final String CORPUS_MALFORMED = "corpus-malformed";

  /** The six L0 bootstrap failure IDs, in specification order. */
  public static final List<String> L0_FAILURE_IDS =
      List.of(
          NOT_DEEP_EQUAL,
          NO_ERROR,
          WRONG_ERROR,
          PANIC,
          CORPUS_MISMATCH,
          CORPUS_MALFORMED);

  /** All fifteen registered TF01/VER05/VER06 failure IDs. */
  public static final List<String> REGISTERED_FAILURE_IDS = buildRegisteredIds();

  private static final Set<String> REGISTERED_SET = Set.copyOf(REGISTERED_FAILURE_IDS);

  private static List<String> buildRegisteredIds() {
    List<String> all = new ArrayList<>(15);
    all.addAll(L0_FAILURE_IDS);
    all.addAll(com.codingadventures.testbootstrap.pbt.FailureIds.ALL);
    all.addAll(com.codingadventures.testbootstrap.fuzz.FailureIds.ALL);
    return Collections.unmodifiableList(all);
  }

  /**
   * True iff {@code candidate} is one of the 15 registered protocol failure IDs.
   * Rejects {@code null}, empty strings, whitespace, case mismatches, and
   * homoglyphs.
   */
  public static boolean isRegisteredFailureId(String candidate) {
    return candidate != null && REGISTERED_SET.contains(candidate);
  }
}
