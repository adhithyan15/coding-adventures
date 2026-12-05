package com.codingadventures.testbootstrap.l0;

import com.codingadventures.testbootstrap.prng.SplitMix64;
import com.codingadventures.testbootstrap.tfv.Tfv;
import com.codingadventures.testbootstrap.tfv.TfvRecord;
import com.codingadventures.testbootstrap.tfv.TfvValue;
import java.io.Serial;
import java.util.ArrayList;
import java.util.List;
import java.util.Objects;

/**
 * Pure in-memory evaluator for the TF01 section 4 self-corpus
 * ({@code code/specs/fixtures/test-bootstrap-v1/cases.tfv}, 85 cases).
 *
 * <pre>
 *   deep_equal / error_is   runs the verdict core through Ctx (so --sabotage applies)
 *   failure_id_valid        checks FailureIds.isRegisteredFailureId
 *   splitmix64 / fnv1a64    checks PRNG / FNV-1a vectors
 *   shuffle / sub_seed      checks deterministic order and test isolation
 *   tfv_reject              asserts Tfv.parseFile rejects invalid TFV documents
 * </pre>
 *
 * <p>Performs no file or environment I/O; callers supply parsed {@link TfvRecord}s.
 */
public final class SelfCorpus {
  private SelfCorpus() {}

  private static final class MalformedCorpusException extends RuntimeException {
    @Serial private static final long serialVersionUID = 1L;

    MalformedCorpusException(String message) {
      super(message);
    }
  }

  /** Builds a {@link Suite} with one test per record in {@code records}. */
  public static Suite buildSuite(List<TfvRecord> records) {
    Objects.requireNonNull(records, "records must not be null");
    Suite suite = new Suite();
    for (TfvRecord record : records) {
      Objects.requireNonNull(record, "record must not be null");
      suite.add(record.id(), ctx -> evaluateSafely(ctx, record));
    }
    return suite;
  }

  private static Verdict evaluateSafely(Ctx ctx, TfvRecord record) {
    try {
      return evaluate(ctx, record);
    } catch (MalformedCorpusException e) {
      return Verdict.fail(FailureIds.CORPUS_MALFORMED, e.getMessage());
    }
  }

  static Verdict evaluate(Ctx ctx, TfvRecord record) {
    String op = textField(record, "op");
    return switch (op) {
      case "deep_equal" -> {
        Verdict got = ctx.deepEqual(field(record, "actual"), field(record, "expected"));
        yield expectVerdict(record, got);
      }
      case "error_is" -> {
        TfvValue raisedVal = field(record, "raised");
        String raised =
            raisedVal.isNull()
                ? null
                : raisedVal
                    .asText()
                    .orElseThrow(() -> new MalformedCorpusException("raised must be null or text"));
        Verdict got = ctx.errorIs(raised, textField(record, "expected"));
        yield expectVerdict(record, got);
      }
      case "failure_id_valid" -> {
        boolean got = FailureIds.isRegisteredFailureId(textField(record, "input"));
        boolean want = boolField(record, "valid");
        yield agree(got == want, "failure-ID membership disagrees");
      }
      case "splitmix64" -> {
        SplitMix64 rng = new SplitMix64(u64Field(record, "seed"));
        List<Long> want = u64ListField(record, "outputs");
        List<String> gotStrs = new ArrayList<>(want.size());
        boolean allEqual = true;
        for (long w : want) {
          long g = rng.nextU64();
          gotStrs.add(Long.toUnsignedString(g));
          if (g != w) {
            allEqual = false;
          }
        }
        yield agree(allEqual, "outputs " + gotStrs);
      }
      case "fnv1a64" -> {
        long got = SplitMix64.fnv1a64(bytesField(record, "input"));
        long want = u64Field(record, "hash");
        yield agree(got == want, "hash " + Long.toUnsignedString(got));
      }
      case "shuffle" -> {
        List<String> ids = textListField(record, "ids");
        List<String> want = textListField(record, "order");
        List<String> got = SplitMix64.shuffleOrder(u64Field(record, "seed"), ids);
        yield agree(got.equals(want), "order " + got);
      }
      case "sub_seed" -> {
        long got = SplitMix64.subSeed(u64Field(record, "seed"), textField(record, "test_id"));
        long want = u64Field(record, "sub_seed");
        yield agree(got == want, "sub-seed " + Long.toUnsignedString(got));
      }
      case "tfv_reject" -> {
        String text = textField(record, "text");
        try {
          Tfv.parseFile(text);
          yield Verdict.fail(
              FailureIds.CORPUS_MISMATCH, "the parser accepted a text it must reject");
        } catch (Tfv.InvalidTfvException expectedRejection) {
          yield Verdict.PASS;
        }
      }
      default -> throw new MalformedCorpusException("unknown op \"" + op + "\"");
    };
  }

  private static Verdict expectVerdict(TfvRecord record, Verdict got) {
    String want = textField(record, "verdict");
    if ("pass".equals(want)) {
      if (got instanceof Verdict.Pass) {
        return Verdict.PASS;
      }
      String id = ((Verdict.Fail) got).failureId();
      return Verdict.fail(
          FailureIds.CORPUS_MISMATCH,
          "disagrees with the corpus: corpus expects pass, the core said fail (" + id + ")");
    }
    if ("fail".equals(want)) {
      String wantId = textField(record, "failure_id");
      if (got instanceof Verdict.Fail f && wantId.equals(f.failureId())) {
        return Verdict.PASS;
      }
      String said =
          got instanceof Verdict.Pass
              ? "pass"
              : "fail (" + ((Verdict.Fail) got).failureId() + ")";
      return Verdict.fail(
          FailureIds.CORPUS_MISMATCH,
          "disagrees with the corpus: corpus expects fail ("
              + wantId
              + "), the core said "
              + said);
    }
    throw new MalformedCorpusException("verdict must be pass or fail, got \"" + want + "\"");
  }

  private static Verdict agree(boolean ok, String detail) {
    return ok
        ? Verdict.PASS
        : Verdict.fail(FailureIds.CORPUS_MISMATCH, "disagrees with the corpus: " + detail);
  }

  private static TfvValue field(TfvRecord record, String name) {
    return record
        .field(name)
        .orElseThrow(() -> new MalformedCorpusException("missing field \"" + name + "\""));
  }

  private static String textField(TfvRecord record, String name) {
    return field(record, name)
        .asText()
        .orElseThrow(() -> new MalformedCorpusException(name + " must be text"));
  }

  private static boolean boolField(TfvRecord record, String name) {
    return field(record, name)
        .asBool()
        .orElseThrow(() -> new MalformedCorpusException(name + " must be bool"));
  }

  private static long u64Field(TfvRecord record, String name) {
    return field(record, name)
        .asU64()
        .orElseThrow(() -> new MalformedCorpusException(name + " must be a u64"));
  }

  private static byte[] bytesField(TfvRecord record, String name) {
    return field(record, name)
        .asBytes()
        .orElseThrow(() -> new MalformedCorpusException(name + " must be bytes"));
  }

  private static List<TfvValue> listField(TfvRecord record, String name) {
    return field(record, name)
        .asList()
        .orElseThrow(() -> new MalformedCorpusException(name + " must be a list"));
  }

  private static List<Long> u64ListField(TfvRecord record, String name) {
    List<TfvValue> items = listField(record, name);
    List<Long> out = new ArrayList<>(items.size());
    for (TfvValue item : items) {
      out.add(
          item.asU64()
              .orElseThrow(() -> new MalformedCorpusException("expected u64 items in " + name)));
    }
    return out;
  }

  private static List<String> textListField(TfvRecord record, String name) {
    List<TfvValue> items = listField(record, name);
    List<String> out = new ArrayList<>(items.size());
    for (TfvValue item : items) {
      out.add(
          item.asText()
              .orElseThrow(() -> new MalformedCorpusException("expected text items in " + name)));
    }
    return out;
  }
}
