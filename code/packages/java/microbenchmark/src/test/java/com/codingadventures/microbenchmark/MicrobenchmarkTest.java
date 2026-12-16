package com.codingadventures.microbenchmark;

import static com.codingadventures.microbenchmark.TestKit.array;
import static com.codingadventures.microbenchmark.TestKit.check;
import static com.codingadventures.microbenchmark.TestKit.copy;
import static com.codingadventures.microbenchmark.TestKit.equal;
import static com.codingadventures.microbenchmark.TestKit.near;
import static com.codingadventures.microbenchmark.TestKit.object;
import static com.codingadventures.microbenchmark.TestKit.parse;
import static com.codingadventures.microbenchmark.TestKit.test;
import static com.codingadventures.microbenchmark.TestKit.thrown;
import static com.codingadventures.microbenchmark.TestKit.write;

import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import java.io.ByteArrayOutputStream;
import java.io.OutputStream;
import java.io.PrintStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.concurrent.atomic.AtomicLong;

/**
 * The microbenchmark suite, run on test-bootstrap's L0 runner rather than a JUnit discovery run.
 *
 * <p>{@link #main} builds one {@link Suite} out of this class and {@link ReportCodecFormatTest},
 * so a single {@code runTests} task (and a single JaCoCo execution file) covers every case.
 * Reports are inspected and tampered with as plain {@code Map}/{@code List} trees parsed by the
 * in-repo json-value package (see {@link TestKit}); nothing here depends on Jackson or JUnit.
 */
public final class MicrobenchmarkTest {
    private static final Config QUICK = new Config(5, 95, 1.05, 91, 1, 1);

    private MicrobenchmarkTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        addTo(suite);
        ReportCodecFormatTest.addTo(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void addTo(Suite suite) {
        test(suite, "analysisBoundariesAndInvalidObservations", MicrobenchmarkTest::analysisBoundariesAndInvalidObservations);
        test(suite, "replayEnforcesTextTreeAndFileBudgetsBeforePairConversion", MicrobenchmarkTest::replayEnforcesTextTreeAndFileBudgetsBeforePairConversion);
        test(suite, "configValidatesEveryPublicRange", MicrobenchmarkTest::configValidatesEveryPublicRange);
        test(suite, "collectorCalibratesBalancesAndReproducesSeededOrder", MicrobenchmarkTest::collectorCalibratesBalancesAndReproducesSeededOrder);
        test(suite, "collectorRejectsFailuresAndInvalidClock", MicrobenchmarkTest::collectorRejectsFailuresAndInvalidClock);
        test(suite, "reportRoundTripPreservesSigned64AndRejectsTampering", MicrobenchmarkTest::reportRoundTripPreservesSigned64AndRejectsTampering);
        test(suite, "fixtureCopyAndAllPortableCasesConform", MicrobenchmarkTest::fixtureCopyAndAllPortableCasesConform);
        test(suite, "nativeCliProducesAndReplaysFortyPairsAndPropagatesBrokenSink", MicrobenchmarkTest::nativeCliProducesAndReplaysFortyPairsAndPropagatesBrokenSink);
    }

    private static Clock ticks() { AtomicLong clock = new AtomicLong(); return () -> clock.getAndAdd(100); }
    private static Report report(Config config) throws Exception {
        return Microbenchmark.collect(config, 7, n -> 7 * n, n -> 7 * n, ticks());
    }

    /** Every replay of {@code text} must be refused with an IllegalArgumentException. */
    private static void refused(String text) {
        thrown(IllegalArgumentException.class, () -> ReportCodec.replay(text));
    }

    private static void refused(String text, String label) {
        thrown(IllegalArgumentException.class, label, () -> ReportCodec.replay(text));
    }

    private static void analysisBoundariesAndInvalidObservations() {
        List<Pair> fast = new ArrayList<>();
        for (int i = 0; i < 6; i++) fast.add(new Pair(100, 80, i < 3 ? "baseline-first" : "candidate-first"));
        equal("faster", Microbenchmark.analyze(fast, 95, 1.05).verdict());
        thrown(IllegalArgumentException.class, () -> Microbenchmark.analyze(List.of(), 95, 1.05));
        thrown(IllegalArgumentException.class, () -> Microbenchmark.analyze(List.of(new Pair(0, 1, "baseline-first")), 95, 1.05));
        thrown(IllegalArgumentException.class, () -> Microbenchmark.analyze(List.of(new Pair(1, 1, "unknown")), 95, 1.05));
        thrown(IllegalArgumentException.class, () -> Microbenchmark.analyze(fast, 100, 1.05));
        thrown(IllegalArgumentException.class, () -> Microbenchmark.analyze(fast, 95, Double.NaN));
        thrown(IllegalArgumentException.class, () -> Microbenchmark.analyze(
                java.util.Collections.nCopies(10_001, new Pair(1, 1, "baseline-first")), 95, 1.05));
    }

    private static void replayEnforcesTextTreeAndFileBudgetsBeforePairConversion() throws Exception {
        refused(" ".repeat(ReportCodec.MAXIMUM_JSON_BYTES + 1));
        String tooDeep = "[".repeat(129) + "0" + "]".repeat(129);
        refused(tooDeep);
        String tooManyValues = "{\"x\":[" + "0,".repeat(65_535) + "0]}";
        refused(tooManyValues);

        Path oversized = Files.createTempFile("java-microbenchmark-replay", ".json");
        try {
            Files.write(oversized, new byte[ReportCodec.MAXIMUM_JSON_BYTES + 1]);
            thrown(IllegalArgumentException.class, () -> ReportCodec.readFile(oversized));
        } finally {
            Files.deleteIfExists(oversized);
        }
    }

    private static void configValidatesEveryPublicRange() {
        Config.defaults().validate();
        thrown(IllegalArgumentException.class, () -> new Config(0, 95, 1.05, 0, 1, 1).validate());
        thrown(IllegalArgumentException.class, () -> new Config(10_001, 95, 1.05, 0, 1, 1).validate());
        thrown(IllegalArgumentException.class, () -> new Config(1, 0, 1.05, 0, 1, 1).validate());
        thrown(IllegalArgumentException.class, () -> new Config(1, 100, 1.05, 0, 1, 1).validate());
        thrown(IllegalArgumentException.class, () -> new Config(1, 95, 1.0, 0, 1, 1).validate());
        thrown(IllegalArgumentException.class, () -> new Config(1, 95, Double.POSITIVE_INFINITY, 0, 1, 1).validate());
        thrown(IllegalArgumentException.class, () -> new Config(1, 95, 1.05, 0, 0, 1).validate());
        thrown(IllegalArgumentException.class, () -> new Config(1, 95, 1.05, 0, 1, 0).validate());
    }

    private static void collectorCalibratesBalancesAndReproducesSeededOrder() throws Exception {
        Report first = report(QUICK);
        Report second = report(QUICK);
        equal(1L, first.batchSize());
        equal(first.pairs().stream().map(Pair::order).toList(), second.pairs().stream().map(Pair::order).toList());
        long base = first.pairs().stream().filter(p -> p.order().equals("baseline-first")).count();
        equal(3L, base);
        equal(5, first.pairs().size());
        Config hugeBatch = new Config(1, 95, 1.05, Long.MIN_VALUE, 1, Long.MAX_VALUE);
        equal(Long.MIN_VALUE, hugeBatch.seed());
        equal(Long.MAX_VALUE, hugeBatch.maxBatch());
    }

    private static void collectorRejectsFailuresAndInvalidClock() {
        thrown(IllegalArgumentException.class, () -> Microbenchmark.collect(QUICK, 7, n -> 8 * n, n -> 7 * n, ticks()));
        thrown(Exception.class, () -> Microbenchmark.collect(QUICK, 7, n -> { throw new Exception("callback"); }, n -> 7 * n, ticks()));
        AtomicLong backwards = new AtomicLong(10);
        Clock regressing = () -> backwards.getAndAdd(-1);
        thrown(IllegalArgumentException.class, () -> Microbenchmark.collect(QUICK, 7, n -> 7 * n, n -> 7 * n, regressing));
        thrown(IllegalArgumentException.class, () -> Microbenchmark.collect(QUICK, 7, n -> 7 * n, n -> 7 * n, () -> -1));
        Config exhausted = new Config(2, 95, 1.05, 0, 100, 1);
        thrown(IllegalArgumentException.class, () -> Microbenchmark.collect(exhausted, 7, n -> 7 * n, n -> 7 * n, () -> 5));
        Config overflow = new Config(1, 95, 1.05, 0, 200, 2);
        thrown(ArithmeticException.class, () -> Microbenchmark.collect(overflow, Long.MAX_VALUE, n -> Long.MAX_VALUE, n -> Long.MAX_VALUE, ticks()));
    }

    private static void reportRoundTripPreservesSigned64AndRejectsTampering() throws Exception {
        Config boundary = new Config(1, 95, 1.05, Long.MIN_VALUE, 1, Long.MAX_VALUE);
        Report raw = new Report(boundary, Long.MAX_VALUE, List.of(new Pair(Long.MAX_VALUE, Long.MAX_VALUE, "baseline-first")),
                Microbenchmark.analyze(List.of(new Pair(Long.MAX_VALUE, Long.MAX_VALUE, "baseline-first")), 95, 1.05));
        String encoded = ReportCodec.toJson(raw, List.of("bench"), "r", "Java 21", "Windows", "x86_64");
        check(encoded.contains("-9223372036854775808"), "encoded report keeps Long.MIN_VALUE");
        check(encoded.contains("9223372036854775807"), "encoded report keeps Long.MAX_VALUE");
        Report decoded = ReportCodec.replay(encoded);
        equal(Long.MIN_VALUE, decoded.config().seed());
        equal(Long.MAX_VALUE, decoded.pairs().getFirst().baselineNs());
        equal(Long.MAX_VALUE, decoded.batchSize());
        long beyondSafeInteger = 9_007_199_254_740_993L;
        Pair precisePair = new Pair(beyondSafeInteger, beyondSafeInteger, "baseline-first");
        Report preciseReport = new Report(new Config(1, 95, 1.05, 0, 1, 1), 1, List.of(precisePair), Microbenchmark.analyze(List.of(precisePair), 95, 1.05));
        String preciseJson = ReportCodec.toJson(preciseReport, List.of("bench"), "r", "Java", "Windows", "x64");
        check(preciseJson.contains("9007199254740993"), "integers past 2^53 are written exactly");
        equal(beyondSafeInteger, ReportCodec.replay(preciseJson).pairs().getFirst().baselineNs());

        Report valid = report(QUICK);
        String balanced = ReportCodec.toJson(valid, List.of("bench"), "r", "Java 21", "Windows", "x86_64");
        // Make every pair "baseline-first": the order is no longer balanced, so replay must refuse it.
        Map<String, Object> node = object(parse(balanced));
        for (Object row : array(node.get("pairs"))) object(row).put("order", "baseline-first");
        refused(write(node));
        refused(encoded.replace("9223372036854775807", "9223372036854775808"));
        String genericWorkload = encoded.replace("indexed-array-sum-4096", "dependent-link-order");
        Map<String, Object> genericNode = object(parse(genericWorkload));
        genericNode.put("profile", "native-go");
        equal(decoded.pairs(), ReportCodec.replay(write(genericNode)).pairs());
        array(genericNode.get("invocation")).add(1, "");
        ReportCodec.replay(write(genericNode));
        genericNode.remove("invocation");
        genericNode.put("invocation", new ArrayList<>());
        ReportCodec.replay(write(genericNode));
        genericNode.put("workload", " ");
        ReportCodec.replay(write(genericNode));
        genericNode.put("workload", new String(Character.toChars(0x1F680)));
        ReportCodec.replay(write(genericNode));
        genericNode.put("workload", "�");
        ReportCodec.replay(write(genericNode));
        genericNode.put("workload", "literal" + (char) 92 + "uD800");
        ReportCodec.replay(write(genericNode));
        for (String surrogate : List.of("\\" + "uD800", "\\" + "uDFFF")) {
            refused(encoded.replace("indexed-array-sum-4096", surrogate));
        }
        genericNode.put("workload", "");
        refused(write(genericNode));
        genericNode.put("workload", " \t\n\r\f" + (char) 11);
        refused(write(genericNode));
        genericNode.put("workload", "\0");
        refused(write(genericNode));
        genericNode.put("workload", "dependent\0link");
        refused(write(genericNode));
        genericNode.put("workload", null);
        refused(write(genericNode));
        genericNode.put("workload", 1L);
        refused(write(genericNode));
        Map<String, Object> extraConfig = object(parse(encoded));
        object(extraConfig.get("config")).put("extra", 1L);
        refused(write(extraConfig));
        refused("{\"x\":1,\"x\":2}");
        refused(encoded + "{}");
        Map<String, Object> profileNode = object(parse(balanced));
        profileNode.put("profile", "portable");
        ReportCodec.replay(write(profileNode));

        Map<String, Object> metadataBase = object(parse(balanced));
        metadataBase.put("profile", "portable");
        for (String field : List.of("workload", "revision", "runtime", "os", "arch", "profile", "invocation")) {
            Map<String, Object> withNul = object(copy(metadataBase));
            if (field.equals("invocation")) array(withNul.get(field)).set(0, "argument\0with-nul");
            else withNul.put(field, "metadata\0with-nul");
            refused(write(withNul), field);
        }
        for (String field : List.of("workload", "revision", "runtime", "os", "arch", "profile")) {
            Map<String, Object> withEmptyMetadata = object(copy(metadataBase));
            withEmptyMetadata.put(field, "");
            refused(write(withEmptyMetadata), field);
        }
    }

    private static void fixtureCopyAndAllPortableCasesConform() throws Exception {
        Path local = Path.of("testdata", "microbenchmark-pairs-v1.json");
        Path canonical = Path.of("../../../specs/fixtures/microbenchmark-pairs-v1.json");
        check(Arrays.equals(Files.readAllBytes(canonical), Files.readAllBytes(local)), "fixture copy matches the canonical spec fixture");
        Map<String, Object> root = object(parse(Files.readString(local)));
        for (Object entry : array(root.get("cases"))) {
            Map<String, Object> sample = object(entry);
            List<Pair> pairs = new ArrayList<>();
            long baseline = ((Number) sample.get("baseline_ns")).longValue();
            for (Object duration : array(sample.get("candidate_ns"))) pairs.add(new Pair(baseline, ((Number) duration).longValue(), "baseline-first"));
            Analysis actual = Microbenchmark.analyze(pairs, ((Number) root.get("confidence_percent")).intValue(), ((Number) root.get("minimum_factor")).doubleValue());
            String name = (String) sample.get("name");
            near(((Number) sample.get("ratio")).doubleValue(), actual.ratio(), 1e-12, name);
            equal(sample.get("verdict"), actual.verdict());
            List<Object> interval = sample.get("interval") == null ? null : array(sample.get("interval"));
            if (interval == null) check(!actual.hasInterval(), name + ": no interval expected");
            else {
                near(((Number) interval.get(0)).doubleValue(), actual.low(), 1e-12, name);
                near(((Number) interval.get(1)).doubleValue(), actual.high(), 1e-12, name);
            }
        }
    }

    private static void nativeCliProducesAndReplaysFortyPairsAndPropagatesBrokenSink() throws Exception {
        ByteArrayOutputStream stdout = new ByteArrayOutputStream();
        var status = ArrayMicrobenchmark.run(new String[] {"--pairs", "40", "--target-ns", "1", "--max-batch", "1", "--revision", "test"}, stdout, System.err, ticks());
        equal(0, status);
        Report parsed = ReportCodec.replay(stdout.toString(java.nio.charset.StandardCharsets.UTF_8));
        equal(40, parsed.pairs().size());
        equal(20L, parsed.pairs().stream().filter(p -> p.order().equals("baseline-first")).count());
        ByteArrayOutputStream allOptions = new ByteArrayOutputStream();
        equal(0, ArrayMicrobenchmark.run(new String[] {"--pairs", "2", "--confidence", "90", "--factor", "1.1", "--seed", "-9223372036854775808", "--target-ns", "1", "--max-batch", "1", "--revision", "opts"}, allOptions, System.err, ticks()));
        equal(2, ReportCodec.replay(allOptions.toString(java.nio.charset.StandardCharsets.UTF_8)).pairs().size());
        ByteArrayOutputStream replayOut = new ByteArrayOutputStream();
        Path reportFile = Files.createTempFile("java-microbenchmark", ".json");
        try {
            Files.writeString(reportFile, stdout.toString(java.nio.charset.StandardCharsets.UTF_8));
            equal(0, ArrayMicrobenchmark.run(new String[] {"--replay", reportFile.toString()}, replayOut, System.err, ticks()));
            check(replayOut.toString(java.nio.charset.StandardCharsets.UTF_8).contains("replay valid: 40 pairs"), "replay prints its verdict");
        } finally { Files.deleteIfExists(reportFile); }
        equal(0, ArrayMicrobenchmark.run(new String[] {"--help"}, new ByteArrayOutputStream(), System.err, ticks()));
        equal(1, ArrayMicrobenchmark.run(new String[] {"--unknown", "x"}, new ByteArrayOutputStream(), System.err, ticks()));
        equal(1, ArrayMicrobenchmark.run(new String[] {"--seed"}, new ByteArrayOutputStream(), System.err, ticks()));
        OutputStream broken = new OutputStream() { @Override public void write(int b) throws java.io.IOException { throw new java.io.IOException("broken"); } };
        equal(1, ArrayMicrobenchmark.run(new String[] {"--pairs", "1", "--target-ns", "1", "--max-batch", "1"}, broken, System.err, ticks()));
        PrintStream brokenPrint = new PrintStream(broken);
        equal(1, ArrayMicrobenchmark.run(new String[] {"--pairs", "1", "--target-ns", "1", "--max-batch", "1"}, brokenPrint, System.err, ticks()));
    }
}
