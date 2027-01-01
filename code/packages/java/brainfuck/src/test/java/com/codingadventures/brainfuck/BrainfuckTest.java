package com.codingadventures.brainfuck;

import com.codingadventures.testbootstrap.corpusjson.StrictJson;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.testbootstrap.prng.SplitMix64;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.HexFormat;
import java.util.List;
import java.util.Map;

/** Executes all 56 brainfuck-interpreter-v1 vectors, security showcase, PBT, and fuzz tests. */
public final class BrainfuckTest {
    private static final Path CORPUS_PATH =
            Path.of("../../../specs/fixtures/brainfuck-interpreter-v1/cases.json");
    private static final HexFormat HEX = HexFormat.of();
    private static final int PBT_CASES = 200;
    private static final int FUZZ_ITERS = 10_000;

    private BrainfuckTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        suite.add("corpus/brainfuck-interpreter-v1", ctx -> runCorpus());
        suite.add("security/null-and-unicode-validation", ctx -> runNullAndUnicodeTests());
        suite.add("security/limits-and-nesting", ctx -> runLimitTests());
        suite.add("security/defensive-copy-isolation", ctx -> runDefensiveCopyTests());
        suite.add("security/error-messages-blind", ctx -> runErrorMessageTests());
        suite.add("pbt/splitmix64-200", ctx -> runPropertyTests());
        suite.add("fuzz/splitmix64-10000", ctx -> runFuzzLoop());
        System.exit(L0Runner.runMain(suite, args));
    }

    private static int nextBound(SplitMix64 rng, int n) {
        return (int) rng.bounded(n);
    }

    @SuppressWarnings("unchecked")
    private static Map<String, Object> asMap(Object obj) {
        return (Map<String, Object>) obj;
    }

    @SuppressWarnings("unchecked")
    private static List<Object> asList(Object obj) {
        return (List<Object>) obj;
    }

    private static int asInt(Object obj) {
        return Integer.parseInt(((StrictJson.JsonNumber) obj).text());
    }

    private static String asString(Object obj) {
        return (String) obj;
    }

    private static String expandSource(Object raw) {
        StringBuilder sb = new StringBuilder();
        for (Object part : asList(raw)) {
            if (part instanceof String s) {
                sb.append(s);
            } else {
                List<Object> pair = asList(part);
                sb.append(asString(pair.get(0)).repeat(asInt(pair.get(1))));
            }
        }
        return sb.toString();
    }

    private static Verdict runCorpus() {
        byte[] bytes;
        try {
            bytes = Files.readAllBytes(CORPUS_PATH);
        } catch (IOException ex) {
            return Verdict.fail(FailureIds.CORPUS_MALFORMED, "failed to read corpus");
        }
        Map<String, Object> doc = asMap(StrictJson.parse(bytes));
        List<Object> cases = asList(doc.get("cases"));
        if (cases.size() != 56) {
            return Verdict.fail(FailureIds.CORPUS_MALFORMED, "expected 56 corpus vectors");
        }
        for (Object rawCase : cases) {
            Verdict v = runOneCase(asMap(rawCase));
            if (!v.isPass()) {
                return v;
            }
        }
        return Verdict.pass();
    }

    private static Verdict runOneCase(Map<String, Object> c) {
        String id = asString(c.get("id"));
        String source = expandSource(c.get("source"));
        byte[] stdin = HEX.parseHex(asString(c.get("stdin_hex")));
        int maxSteps = c.get("max_steps") == null ? Constants.DEFAULT_MAX_STEPS : asInt(c.get("max_steps"));
        int maxOut = c.get("max_output_bytes") == null ? Constants.DEFAULT_MAX_OUTPUT_BYTES : asInt(c.get("max_output_bytes"));
        Map<String, Object> expect = asMap(c.get("expect"));
        String ending = asString(expect.get("ending"));

        return switch (ending) {
            case "returned" -> {
                byte[] expectedOut = HEX.parseHex(asString(expect.get("stdout_hex")));
                BrainfuckResult res = BrainfuckInterpreter.run(source, stdin, maxSteps, maxOut);
                if (!Arrays.equals(expectedOut, res.stdoutBytes())) {
                    yield Verdict.fail(FailureIds.NOT_DEEP_EQUAL, id + " stdout mismatch");
                }
                yield Verdict.pass();
            }
            case "refused" -> {
                String reason = asString(expect.get("reason"));
                try {
                    BrainfuckInterpreter.run(source, stdin, maxSteps, maxOut);
                    yield Verdict.fail(FailureIds.NO_ERROR, id + " expected refusal");
                } catch (BrainfuckException ex) {
                    if (!reason.equals(ex.kind().wireName())) {
                        yield Verdict.fail(FailureIds.WRONG_ERROR, id + " wrong refusal kind");
                    }
                    if (ex instanceof BrainfuckException.UnmatchedBracketException ub) {
                        if (ub.line() != asInt(expect.get("line")) || ub.column() != asInt(expect.get("column"))) {
                            yield Verdict.fail(FailureIds.NOT_DEEP_EQUAL, id + " bracket position mismatch");
                        }
                    }
                    yield Verdict.pass();
                }
            }
            case "trapped" -> {
                String trap = asString(expect.get("trap"));
                byte[] expectedOut = HEX.parseHex(asString(expect.get("stdout_hex")));
                try {
                    BrainfuckInterpreter.run(source, stdin, maxSteps, maxOut);
                    yield Verdict.fail(FailureIds.NO_ERROR, id + " expected trap");
                } catch (BrainfuckException ex) {
                    if (!trap.equals(ex.kind().wireName())) {
                        yield Verdict.fail(FailureIds.WRONG_ERROR, id + " wrong trap kind");
                    }
                    byte[] partial = extractPartial(ex);
                    if (!Arrays.equals(expectedOut, partial)) {
                        yield Verdict.fail(FailureIds.NOT_DEEP_EQUAL, id + " partial stdout mismatch");
                    }
                    yield Verdict.pass();
                }
            }
            default -> Verdict.fail(FailureIds.CORPUS_MALFORMED, "unknown ending: " + ending);
        };
    }

    private static byte[] extractPartial(BrainfuckException ex) {
        if (ex instanceof BrainfuckException.TapeBoundsException tb) {
            return tb.partialStdout();
        }
        if (ex instanceof BrainfuckException.StepLimitExceededException sl) {
            return sl.partialStdout();
        }
        if (ex instanceof BrainfuckException.OutputLimitExceededException ol) {
            return ol.partialStdout();
        }
        return new byte[0];
    }

    private static Verdict runNullAndUnicodeTests() {
        try {
            BrainfuckProgram.compile(null);
            return Verdict.fail(FailureIds.NO_ERROR, "null source did not throw");
        } catch (BrainfuckException.InvalidInputException expected) {
            // ok
        }
        try {
            BrainfuckProgram.compile(".").execute(null, 10, 10);
            return Verdict.fail(FailureIds.NO_ERROR, "null input did not throw");
        } catch (BrainfuckException.InvalidInputException expected) {
            // ok
        }
        // Supplementary Unicode comment counts as 1 code point (col 2), not 2 UTF-16 units.
        try {
            BrainfuckProgram.compile("\uD83D\uDE00]");
            return Verdict.fail(FailureIds.NO_ERROR, "unicode unmatched did not throw");
        } catch (BrainfuckException.UnmatchedBracketException ub) {
            if (ub.line() != 1 || ub.column() != 2) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "unicode column mismatch");
            }
        }
        // Convenience overloads
        BrainfuckResult r1 = BrainfuckInterpreter.run("++.");
        BrainfuckResult r2 = BrainfuckInterpreter.run(",.", new byte[] { 0x5A });
        if (r1.stdoutBytes()[0] != 2 || r2.stdoutBytes()[0] != 0x5A || r1.pointer() != 0 || r1.steps() != 3) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "convenience overload mismatch");
        }
        return Verdict.pass();
    }

    private static Verdict runLimitTests() {
        // MAX_LOOP_NESTING = 83 succeeds; 84 fails.
        String ok83 = "[".repeat(Constants.MAX_LOOP_NESTING) + "]".repeat(Constants.MAX_LOOP_NESTING);
        BrainfuckProgram p83 = BrainfuckProgram.compile(ok83);
        if (p83.length() != Constants.MAX_LOOP_NESTING * 2 || p83.commands().length != Constants.MAX_LOOP_NESTING * 2) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "program length mismatch");
        }
        if (p83.execute().stdoutBytes().length != 0) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "83 nesting stdout");
        }
        try {
            BrainfuckProgram.compile("a".repeat(Constants.MAX_SOURCE_RUNES + 1));
            return Verdict.fail(FailureIds.NO_ERROR, "oversized source did not throw");
        } catch (BrainfuckException.SourceTooLargeException expected) {
            // ok
        }
        int[][] badBudgets = new int[][] {
            { 0, 1 }, { Constants.MAX_STEPS_LIMIT + 1, 1 }, { 1, -1 }, { 1, Constants.MAX_OUTPUT_BYTES_LIMIT + 1 }
        };
        for (int[] b : badBudgets) {
            try {
                BrainfuckProgram.compile("").execute(new byte[0], b[0], b[1]);
                return Verdict.fail(FailureIds.NO_ERROR, "bad budget did not throw");
            } catch (BrainfuckException.InvalidBudgetException expected) {
                // ok
            }
        }
        return Verdict.pass();
    }

    private static Verdict runDefensiveCopyTests() {
        byte[] input = new byte[] { 0x41 };
        BrainfuckResult res = BrainfuckProgram.compile(",.").execute(input, 100, 100);
        input[0] = 0x7F;
        byte[] out = res.stdoutBytes();
        out[0] = 0x00;
        if (res.stdoutBytes()[0] != 0x41) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "result stdout mutated");
        }
        byte[] raw = new byte[] { 0x01 };
        BrainfuckException.TapeBoundsException tb = new BrainfuckException.TapeBoundsException(raw);
        BrainfuckException.StepLimitExceededException sl = new BrainfuckException.StepLimitExceededException(raw);
        BrainfuckException.OutputLimitExceededException ol = new BrainfuckException.OutputLimitExceededException(raw);
        raw[0] = 0x7E;
        byte[] t1 = tb.partialStdout();
        t1[0] = 0x00;
        if (tb.partialStdout()[0] != 0x01 || sl.partialStdout()[0] != 0x01 || ol.partialStdout()[0] != 0x01) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "trap partialStdout mutated");
        }
        return Verdict.pass();
    }

    private static Verdict runErrorMessageTests() {
        String secret = "SECRET_BF_SOURCE_999";
        List<BrainfuckException> all = List.of(
                new BrainfuckException.UnmatchedBracketException(2, 5),
                new BrainfuckException.NestingLimitException(),
                new BrainfuckException.SourceTooLargeException(),
                new BrainfuckException.InvalidBudgetException(),
                new BrainfuckException.InvalidInputException(),
                new BrainfuckException.TapeBoundsException(null),
                new BrainfuckException.StepLimitExceededException(null),
                new BrainfuckException.OutputLimitExceededException(null));
        for (BrainfuckException ex : all) {
            if (ex.getMessage() == null || ex.getMessage().isEmpty() || ex.getMessage().contains(secret)) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "bad error message");
            }
        }
        return Verdict.pass();
    }

    private static Verdict runPropertyTests() {
        SplitMix64 rng = new SplitMix64(0xBF08_0001_2027L);
        for (int i = 0; i < PBT_CASES; i++) {
            int n = nextBound(rng, 24);
            byte[] payload = new byte[n];
            StringBuilder src = new StringBuilder();
            for (int j = 0; j < n; j++) {
                payload[j] = (byte) nextBound(rng, 256);
                src.append(",.");
            }
            BrainfuckResult res = BrainfuckInterpreter.run(src.toString(), payload);
            if (!Arrays.equals(payload, res.stdoutBytes()) || res.steps() != n * 2) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "pbt echo mismatch");
            }
        }
        return Verdict.pass();
    }

    private static Verdict runFuzzLoop() {
        char[] alphabet = { '>', '<', '+', '-', '.', ',', '[', ']', 'a', '\n' };
        SplitMix64 rng = new SplitMix64(0xF022_BF08_0001L);
        for (int i = 0; i < FUZZ_ITERS; i++) {
            int len = nextBound(rng, 32);
            StringBuilder sb = new StringBuilder(len);
            for (int j = 0; j < len; j++) {
                sb.append(alphabet[nextBound(rng, alphabet.length)]);
            }
            try {
                BrainfuckInterpreter.run(sb.toString(), new byte[] { 1, 2, 3 }, 64, 16);
            } catch (BrainfuckException expected) {
                // Only typed BrainfuckException is allowed.
            }
        }
        return Verdict.pass();
    }
}
