package com.codingadventures.markovchain;

import com.codingadventures.testbootstrap.corpusjson.StrictJson;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.testbootstrap.prng.SplitMix64;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;

/** Executes all 37 markov-chain-v1 vectors, security showcase, PBT, and fuzz tests. */
public final class MarkovChainTest {
    private static final Path CORPUS_PATH =
            Path.of("../../../specs/fixtures/markov-chain-v1/cases.json");
    private static final int PBT_CASES = 200;
    private static final int FUZZ_ITERS = 10_000;

    private MarkovChainTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        suite.add("corpus/markov-chain-v1", ctx -> runCorpus());
        suite.add("security/null-and-unicode-scalars", ctx -> runNullAndUnicodeTests());
        suite.add("security/atomic-resource-limits", ctx -> runLimitTests());
        suite.add("security/ergodicity-and-edge-cases", ctx -> runErgodicityTests());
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

    private static double asDouble(Object obj) {
        return Double.parseDouble(((StrictJson.JsonNumber) obj).text());
    }

    private static String asString(Object obj) {
        return (String) obj;
    }

    private static List<String> asStringList(Object obj) {
        List<Object> raw = asList(obj);
        List<String> out = new ArrayList<>(raw.size());
        for (Object item : raw) {
            out.add(asString(item));
        }
        return out;
    }

    private static List<Double> asDoubleList(Object obj) {
        if (obj == null) {
            return List.of();
        }
        List<Object> raw = asList(obj);
        List<Double> out = new ArrayList<>(raw.size());
        for (Object item : raw) {
            out.add(asDouble(item));
        }
        return out;
    }

    private static MarkovChain buildChain(Map<String, Object> c) {
        int order = asInt(c.get("order"));
        double smoothing = asDouble(c.get("smoothing"));
        List<String> init = c.get("initial_states") == null ? List.of() : asStringList(c.get("initial_states"));
        MarkovChain mc = new MarkovChain(order, smoothing, init);
        if (c.get("train_sequences") != null) {
            for (Object seq : asList(c.get("train_sequences"))) {
                mc.train(asStringList(seq));
            }
        }
        if (c.get("train_strings") != null) {
            for (Object s : asList(c.get("train_strings"))) {
                mc.trainString(asString(s));
            }
        }
        return mc;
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
        if (cases.size() != 37) {
            return Verdict.fail(FailureIds.CORPUS_MALFORMED, "expected 37 corpus vectors");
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
        String op = asString(c.get("operation"));
        String outcome = asString(c.get("outcome"));
        double tol = c.get("tolerance") == null ? 1.0e-9 : asDouble(c.get("tolerance"));

        try {
            if ("construct".equals(op)) {
                buildChain(c);
                return "error".equals(outcome)
                        ? Verdict.fail(FailureIds.NO_ERROR, id + " expected error")
                        : Verdict.pass();
            }
            MarkovChain mc = buildChain(c);
            Object actual = switch (op) {
                case "states" -> mc.states();
                case "probability" -> mc.probability(asStringList(c.get("context")), asString(c.get("target")));
                case "next_state" -> mc.nextStateWithDraw(asStringList(c.get("context")), asDouble(c.get("draw")));
                case "generate" -> mc.generateWithDraws(
                        asStringList(c.get("context")), asInt(c.get("length")), asDoubleList(c.get("draws")));
                case "generate_string" -> mc.generateStringWithDraws(
                        asString(c.get("seed_string")), asInt(c.get("length")), asDoubleList(c.get("draws")));
                case "stationary_distribution" -> mc.stationaryDistribution();
                case "stationary_context_distribution" -> mc.stationaryContextDistribution();
                default -> throw new IllegalStateException("unknown op: " + op);
            };
            if ("error".equals(outcome)) {
                return Verdict.fail(FailureIds.NO_ERROR, id + " expected error");
            }
            return verifyExpected(id, op, c.get("expected"), actual, tol);
        } catch (MarkovChainException ex) {
            if (!"error".equals(outcome)) {
                return Verdict.fail(FailureIds.WRONG_ERROR, id + " unexpected error: " + ex.kind().wireName());
            }
            String expectedKind = asString(c.get("error_kind"));
            if (!expectedKind.equals(ex.kind().wireName())) {
                return Verdict.fail(FailureIds.WRONG_ERROR, id + " wrong error kind");
            }
            return Verdict.pass();
        }
    }

    @SuppressWarnings("unchecked")
    private static Verdict verifyExpected(String id, String op, Object expected, Object actual, double tol) {
        return switch (op) {
            case "states", "generate" ->
                    asStringList(expected).equals(actual)
                            ? Verdict.pass()
                            : Verdict.fail(FailureIds.NOT_DEEP_EQUAL, id + " list mismatch");
            case "next_state", "generate_string" ->
                    asString(expected).equals(actual)
                            ? Verdict.pass()
                            : Verdict.fail(FailureIds.NOT_DEEP_EQUAL, id + " string mismatch");
            case "probability" ->
                    Math.abs(asDouble(expected) - (Double) actual) <= tol
                            ? Verdict.pass()
                            : Verdict.fail(FailureIds.NOT_DEEP_EQUAL, id + " prob mismatch");
            case "stationary_distribution" -> {
                Map<String, Object> expMap = asMap(expected);
                Map<String, Double> actMap = (Map<String, Double>) actual;
                if (expMap.size() != actMap.size()) {
                    yield Verdict.fail(FailureIds.NOT_DEEP_EQUAL, id + " dist size mismatch");
                }
                for (Map.Entry<String, Object> e : expMap.entrySet()) {
                    Double av = actMap.get(e.getKey());
                    if (av == null || Math.abs(asDouble(e.getValue()) - av) > tol) {
                        yield Verdict.fail(FailureIds.NOT_DEEP_EQUAL, id + " dist value mismatch");
                    }
                }
                yield Verdict.pass();
            }
            case "stationary_context_distribution" -> {
                List<Object> expList = asList(expected);
                Map<List<String>, Double> actMap = (Map<List<String>, Double>) actual;
                if (expList.size() != actMap.size()) {
                    yield Verdict.fail(FailureIds.NOT_DEEP_EQUAL, id + " ctx dist size mismatch");
                }
                for (Object item : expList) {
                    Map<String, Object> em = asMap(item);
                    List<String> ctx = asStringList(em.get("context"));
                    Double av = actMap.get(ctx);
                    if (av == null || Math.abs(asDouble(em.get("probability")) - av) > tol) {
                        yield Verdict.fail(FailureIds.NOT_DEEP_EQUAL, id + " ctx dist value mismatch");
                    }
                }
                yield Verdict.pass();
            }
            default -> Verdict.fail(FailureIds.CORPUS_MALFORMED, "unknown op: " + op);
        };
    }

    private static Verdict assertThrowsKind(String label, ErrorKind expected, Runnable action) {
        try {
            action.run();
        } catch (MarkovChainException ex) {
            return ex.kind() == expected
                    ? Verdict.pass()
                    : Verdict.fail(FailureIds.WRONG_ERROR, label + " wrong error kind");
        }
        return Verdict.fail(FailureIds.NO_ERROR, label + " did not throw");
    }

    private static Verdict runNullAndUnicodeTests() {
        // Astral emoji U+1F600 vs BMP U+FF00: scalar order MUST place U+FF00 before U+1F600!
        MarkovChain mc = new MarkovChain(1, 0.0);
        mc.trainString("\u0000\uD83D\uDE00\u0000\uFF00\u0000");
        // States preserve first-seen insertion order: ["\0", "😀", "\uFF00"]
        if (!mc.states().equals(List.of("\u0000", "\uD83D\uDE00", "\uFF00"))) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "insertion order or astral split failed");
        }
        // draw=0.0 picks U+FF00 (0xFF00 < 0x1F600 in Unicode scalar order)
        if (!"\uFF00".equals(mc.nextStateWithDraw(List.of("\u0000"), 0.0))) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "unicode scalar sort failed");
        }
        if (!"\uD83D\uDE00".equals(mc.nextStateWithDraw(List.of("\u0000"), 0.99))) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "unicode scalar upper draw failed");
        }
        if (mc.order() != 1 || mc.smoothing() != 0.0) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "getters mismatch");
        }
        List<Verdict> nullChecks = List.of(
                assertThrowsKind("null init", ErrorKind.UNKNOWN_STATE, () -> new MarkovChain(1, 0.0, null)),
                assertThrowsKind("null elem init", ErrorKind.UNKNOWN_STATE,
                        () -> new MarkovChain(1, 0.0, Arrays.asList("a", null))),
                assertThrowsKind("null train", ErrorKind.UNKNOWN_STATE, () -> mc.train(null)),
                assertThrowsKind("null token", ErrorKind.UNKNOWN_STATE, () -> mc.train(Arrays.asList("a", null))),
                assertThrowsKind("null trainString", ErrorKind.UNKNOWN_STATE, () -> mc.trainString(null)),
                assertThrowsKind("null ctx", ErrorKind.UNKNOWN_STATE, () -> mc.rowDistribution(null)),
                assertThrowsKind("null ctx elem", ErrorKind.UNKNOWN_STATE,
                        () -> mc.rowDistribution(Arrays.asList((String) null))),
                assertThrowsKind("null target", ErrorKind.UNKNOWN_STATE, () -> mc.probability(List.of("a"), null)),
                assertThrowsKind("null seed", ErrorKind.UNKNOWN_STATE, () -> mc.generateWithDraws(null, 2, List.of(0.0))),
                assertThrowsKind("null seed elem", ErrorKind.UNKNOWN_STATE,
                        () -> mc.generateWithDraws(Arrays.asList((String) null), 2, List.of(0.0))),
                assertThrowsKind("null seedString", ErrorKind.UNKNOWN_STATE,
                        () -> mc.generateStringWithDraws(null, 2, List.of(0.0))),
                assertThrowsKind("null draws", ErrorKind.INVALID_DRAW,
                        () -> mc.generateWithDraws(List.of("\u0000"), 2, null)),
                assertThrowsKind("null draw elem", ErrorKind.INVALID_DRAW,
                        () -> mc.generateWithDraws(List.of("\u0000"), 2, Arrays.asList((Double) null))),
                assertThrowsKind("ctx too long", ErrorKind.UNKNOWN_STATE,
                        () -> mc.rowDistribution(List.of("a", "b"))),
                assertThrowsKind("ctx too short", ErrorKind.SEED_TOO_SHORT, () -> mc.rowDistribution(List.of())),
                assertThrowsKind("train too short", ErrorKind.SEED_TOO_SHORT, () -> mc.train(List.of("a"))),
                assertThrowsKind("NaN smoothing", ErrorKind.INVALID_SMOOTHING, () -> new MarkovChain(1, Double.NaN)),
                assertThrowsKind("huge smoothing", ErrorKind.INVALID_SMOOTHING, () -> new MarkovChain(1, 2.0e6)),
                assertThrowsKind("order 33", ErrorKind.INVALID_ORDER, () -> new MarkovChain(33, 0.0)),
                assertThrowsKind("draw 1.0", ErrorKind.INVALID_DRAW, () -> mc.nextStateWithDraw(List.of("\u0000"), 1.0)));
        for (Verdict v : nullChecks) {
            if (!v.isPass()) {
                return v;
            }
        }
        return Verdict.pass();
    }

    private static Verdict runLimitTests() {
        // MAX_STATES exceeded on initialStates
        List<String> tooMany = new ArrayList<>(Constants.MAX_STATES + 1);
        for (int i = 0; i <= Constants.MAX_STATES; i++) {
            tooMany.add("S" + i);
        }
        Verdict v1 = assertThrowsKind("init MAX_STATES", ErrorKind.RESOURCE_LIMIT_EXCEEDED,
                () -> new MarkovChain(1, 0.0, tooMany));
        if (!v1.isPass()) {
            return v1;
        }
        // Atomic rollback when train exceeds MAX_STATES
        MarkovChain mc1 = new MarkovChain(1, 0.0);
        mc1.train(List.of("KEEP", "KEEP"));
        Verdict v2 = assertThrowsKind("train MAX_STATES", ErrorKind.RESOURCE_LIMIT_EXCEEDED, () -> mc1.train(tooMany));
        if (!v2.isPass() || !mc1.states().equals(List.of("KEEP"))) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "train MAX_STATES not atomic");
        }
        // MAX_SEQUENCE_LENGTH exceeded on train & generateWithDraws
        List<String> tooLong = new ArrayList<>(Constants.MAX_SEQUENCE_LENGTH + 1);
        for (int i = 0; i <= Constants.MAX_SEQUENCE_LENGTH; i++) {
            tooLong.add("A");
        }
        Verdict v3 = assertThrowsKind("train MAX_SEQ", ErrorKind.RESOURCE_LIMIT_EXCEEDED, () -> mc1.train(tooLong));
        if (!v3.isPass()) {
            return v3;
        }
        Verdict v4 = assertThrowsKind("gen MAX_LEN", ErrorKind.RESOURCE_LIMIT_EXCEEDED,
                () -> mc1.generateWithDraws(List.of("KEEP"), Constants.MAX_GENERATE_LENGTH + 1, List.of()));
        if (!v4.isPass()) {
            return v4;
        }
        Verdict v5 = assertThrowsKind("gen MAX_SEED", ErrorKind.RESOURCE_LIMIT_EXCEEDED,
                () -> mc1.generateWithDraws(tooLong, 1, List.of()));
        if (!v5.isPass()) {
            return v5;
        }
        // MAX_CONTEXTS exceeded atomically on order-2 chain (2 disjoint batches of ~40k contexts each)
        MarkovChain mc2 = new MarkovChain(2, 0.0);
        List<String> batch0 = new ArrayList<>(40_000);
        for (int a = 0; a < 100; a++) {
            for (int b = 0; b < 200; b++) {
                batch0.add("P" + a);
                batch0.add("Q" + b);
            }
        }
        mc2.train(batch0);
        List<String> batch1 = new ArrayList<>(40_000);
        for (int a = 100; a < 200; a++) {
            for (int b = 0; b < 200; b++) {
                batch1.add("P" + a);
                batch1.add("Q" + b);
            }
        }
        Verdict v6 = assertThrowsKind("train MAX_CONTEXTS", ErrorKind.RESOURCE_LIMIT_EXCEEDED,
                () -> mc2.train(batch1));
        if (!v6.isPass()) {
            return v6;
        }
        return Verdict.pass();
    }

    private static Verdict runErgodicityTests() {
        // Empty smoothed chain
        MarkovChain emptySmooth = new MarkovChain(1, 0.5);
        if (!emptySmooth.rowDistribution(List.of("A")).isEmpty()) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "empty smooth row");
        }
        Verdict v1 = assertThrowsKind("empty stationary", ErrorKind.NOT_ERGODIC, emptySmooth::stationaryDistribution);
        if (!v1.isPass()) {
            return v1;
        }
        // Order-2 stationaryDistribution requires order==1
        MarkovChain order2 = new MarkovChain(2, 0.0);
        order2.trainString("abaabaabaaa");
        Verdict v2 = assertThrowsKind("order2 stationaryDistribution", ErrorKind.INVALID_ORDER,
                order2::stationaryDistribution);
        if (!v2.isPass()) {
            return v2;
        }
        // Transient root (forward BFS visits all nodes, reverse BFS fails!)
        MarkovChain transientRoot = new MarkovChain(1, 0.0);
        transientRoot.train(List.of("R", "A", "B", "A", "A", "B"));
        Verdict v3 = assertThrowsKind("transient root", ErrorKind.NOT_ERGODIC, transientRoot::stationaryDistribution);
        if (!v3.isPass()) {
            return v3;
        }
        // Out-of-vertex transition in order-2 (["b","c"] has no outgoing row)
        MarkovChain openCtx = new MarkovChain(2, 0.0);
        openCtx.trainString("abca");
        Verdict v4 = assertThrowsKind("open order2 ctx", ErrorKind.NOT_ERGODIC, openCtx::stationaryContextDistribution);
        if (!v4.isPass()) {
            return v4;
        }
        // Multi-code-point comparison tie-breaker coverage (different prefixes / lengths)
        MarkovChain prefixChain = new MarkovChain(1, 0.0);
        prefixChain.train(List.of("ab", "a", "ab", "ab"));
        if (!"a".equals(prefixChain.nextStateWithDraw(List.of("ab"), 0.0))) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "prefix scalar sort");
        }
        // Smoothing > 0 with non-zero counts & unknown-state / unobserved order-2 rejection
        MarkovChain sm = new MarkovChain(1, 1.0);
        sm.train(List.of("A", "B"));
        if (Math.abs(sm.probability(List.of("A"), "B") - (2.0 / 3.0)) > 1.0e-9) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "smoothing prob mismatch");
        }
        if (sm.probability(List.of("UNKNOWN_Z"), "A") != 0.0) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "smoothed unknown state must return 0");
        }
        Verdict v5 = assertThrowsKind("smoothed unknown nextState", ErrorKind.UNKNOWN_STATE,
                () -> sm.nextStateWithDraw(List.of("UNKNOWN_Z"), 0.0));
        if (!v5.isPass()) {
            return v5;
        }
        MarkovChain smKnown = new MarkovChain(1, 1.0, List.of("A", "B"));
        if (Math.abs(smKnown.probability(List.of("A"), "B") - 0.5) > 1.0e-9) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "smoothed known unobserved state uniform");
        }
        MarkovChain smOrder2 = new MarkovChain(2, 1.0);
        smOrder2.train(List.of("A", "B", "A"));
        if (!smOrder2.rowDistribution(List.of("B", "B")).isEmpty()) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "smoothed unobserved order-2 ctx must be empty");
        }
        // transitionMatrix() over order-1 and order-2
        Map<List<String>, Map<String, Double>> tm1 = sm.transitionMatrix();
        Map<List<String>, Map<String, Double>> tm2 = order2.transitionMatrix();
        if (tm1.size() != 2 || tm2.size() != 3 || !tm1.containsKey(List.of("A"))) {
            return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "transitionMatrix size mismatch");
        }
        // Non-convergent weakly coupled asymmetric chain (smoothing=1e-5, maxDiff > 1e-6 at iter 10,000)
        MarkovChain slow = new MarkovChain(1, 1.0e-5);
        slow.train(List.of("A", "A"));
        slow.train(List.of("B", "B"));
        slow.train(List.of("B", "B"));
        return assertThrowsKind("non-convergent power iteration", ErrorKind.NOT_ERGODIC, slow::stationaryDistribution);
    }

    private static Verdict runErrorMessageTests() {
        String secret = "SECRET_STATE_XYZ_999";
        List<MarkovChainException> all = List.of(
                new MarkovChainException.InvalidOrderException(),
                new MarkovChainException.InvalidSmoothingException(),
                new MarkovChainException.InvalidLengthException(),
                new MarkovChainException.InvalidDrawException(),
                new MarkovChainException.SeedTooShortException(),
                new MarkovChainException.UnknownStateException(),
                new MarkovChainException.NotErgodicException(),
                new MarkovChainException.ResourceLimitExceededException());
        for (MarkovChainException ex : all) {
            if (ex.getMessage() == null || ex.getMessage().isEmpty() || ex.getMessage().contains(secret)) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "bad error message");
            }
        }
        return Verdict.pass();
    }

    private static Verdict runPropertyTests() {
        SplitMix64 rng = new SplitMix64(0xD280_0001_2027L);
        List<String> alpha = List.of("A", "B", "C");
        for (int i = 0; i < PBT_CASES; i++) {
            double smoothing = 0.1 + nextBound(rng, 20) * 0.05;
            MarkovChain mc = new MarkovChain(1, smoothing);
            int len = 4 + nextBound(rng, 24);
            List<String> seq = new ArrayList<>(len);
            for (int j = 0; j < len; j++) {
                seq.add(alpha.get(nextBound(rng, alpha.size())));
            }
            mc.train(seq);
            Map<String, Double> row = mc.rowDistribution(List.of(mc.states().get(0)));
            double sum = 0.0;
            for (double p : row.values()) {
                sum += p;
            }
            if (Math.abs(sum - 1.0) > 1.0e-9) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "row sum != 1");
            }
            Map<String, Double> pi = mc.stationaryDistribution();
            for (String target : mc.states()) {
                double lhs = 0.0;
                for (String src : mc.states()) {
                    lhs += pi.get(src) * mc.probability(List.of(src), target);
                }
                if (Math.abs(lhs - pi.get(target)) > 1.0e-7) {
                    return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, "stationary balance failed");
                }
            }
        }
        return Verdict.pass();
    }

    private static Verdict runFuzzLoop() {
        SplitMix64 rng = new SplitMix64(0xF022_D280_0001L);
        MarkovChain mc = new MarkovChain(2, 0.0);
        mc.trainString("ababa");
        for (int i = 0; i < FUZZ_ITERS; i++) {
            try {
                int mode = nextBound(rng, 4);
                if (mode == 0) {
                    new MarkovChain(nextBound(rng, 40) - 2, (nextBound(rng, 5) - 2) * 1.0);
                } else if (mode == 1) {
                    mc.nextStateWithDraw(List.of("a", "b"), (nextBound(rng, 6) - 1) * 0.4);
                } else if (mode == 2) {
                    mc.generateWithDraws(List.of("a"), nextBound(rng, 5) - 1, List.of());
                } else {
                    mc.probability(List.of("x", "y"), "z");
                }
            } catch (MarkovChainException expected) {
                // Only typed MarkovChainException is allowed.
            }
        }
        return Verdict.pass();
    }
}
