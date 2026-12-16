package com.codingadventures.rankstatistics;

import static com.codingadventures.rankstatistics.Check.*;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Random;

public final class RankStatisticsTest {

    private RankStatisticsTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "medianEdgesAndDoesNotMutate", RankStatisticsTest::medianEdgesAndDoesNotMutate);
        test(suite, "exactRankMatchesIndependentSignEnumeration", RankStatisticsTest::exactRankMatchesIndependentSignEnumeration);
        test(suite, "deterministicGeneratedSamplesRespectOrderInvariants", RankStatisticsTest::deterministicGeneratedSamplesRespectOrderInvariants);
        test(suite, "sharedFixtureIsPresentAndConforms", RankStatisticsTest::sharedFixtureIsPresentAndConforms);
        test(suite, "wideExactCutoffVectorsPinOrderStatisticEndpoints", RankStatisticsTest::wideExactCutoffVectorsPinOrderStatisticEndpoints);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
                    } catch (RuntimeException | Error e) {
                        throw e;
                    } catch (Throwable t) {
                        throw new AssertionError(t);
                    }
                });
    }

    static void medianEdgesAndDoesNotMutate() {
        double[] values = {4, 1, 3, 2};
        assertEquals(2.5, RankStatistics.median(values));
        assertArrayEquals(new double[] {4, 1, 3, 2}, values);
        double d = Math.nextUp(0.0);
        assertEquals(2 * d, RankStatistics.median(new double[] {d, 2 * d}));
        assertEquals(-2 * d, RankStatistics.median(new double[] {-2 * d, -d}));
        assertEquals(Double.MIN_NORMAL, RankStatistics.median(new double[] {Math.nextDown(Double.MIN_NORMAL), Double.MIN_NORMAL}));
        assertEquals(-Double.MIN_NORMAL, RankStatistics.median(new double[] {-Double.MIN_NORMAL, -Math.nextDown(Double.MIN_NORMAL)}));
        assertEquals(0, RankStatistics.median(new double[] {-Double.MAX_VALUE, Double.MAX_VALUE}));
        assertEquals(Double.MAX_VALUE, RankStatistics.median(new double[] {Double.MAX_VALUE, Double.MAX_VALUE}));
        assertThrows(IllegalArgumentException.class, () -> RankStatistics.median(new double[] {}));
        assertThrows(IllegalArgumentException.class, () -> RankStatistics.median(null));
        assertThrows(IllegalArgumentException.class, () -> RankStatistics.median(new double[] {Double.NaN}));
        assertNull(RankStatistics.medianInterval(new double[] {1.0}, 95));
        assertThrows(IllegalArgumentException.class, () -> RankStatistics.medianInterval(new double[] {1.0}, 0));
    }

    static void exactRankMatchesIndependentSignEnumeration() {
        for (int n = 1; n <= 12; n++) for (int confidence = 1; confidence <= 99; confidence++) {
            int expected = 0;
            for (int k = 1; k <= n / 2; k++) {
                long tail = 0;
                for (long mask = 0; mask < (1L << n); mask++) if (Long.bitCount(mask) < k) tail++;
                if (200 * tail <= (100 - confidence) * (1L << n)) expected = k;
                else break;
            }
            assertEquals(expected, RankStatistics.exactMedianRank(n, confidence));
        }
    }

    static void deterministicGeneratedSamplesRespectOrderInvariants() {
        Random random = new Random(0x5eedL);
        for (int trial = 0; trial < 500; trial++) {
            double[] sample = new double[1 + random.nextInt(96)];
            for (int i = 0; i < sample.length; i++) sample[i] = random.nextInt(2001) - 1000;
            double[] original = sample.clone();
            double median = RankStatistics.median(sample);
            RankStatistics.Interval interval = RankStatistics.medianInterval(sample, 90);
            assertTrue(median >= -1000 && median <= 1000);
            if (interval != null) assertTrue(interval.low() <= median && median <= interval.high());
            assertArrayEquals(original, sample);
        }
    }

    static void sharedFixtureIsPresentAndConforms() throws Exception {
        Path local = Path.of("testdata", "microbenchmark-pairs-v1.json");
        Path canonical = Path.of("../../../specs/fixtures/microbenchmark-pairs-v1.json");
        assertArrayEquals(Files.readAllBytes(canonical), Files.readAllBytes(local));
        Node cases = Node.read(local).path("cases");
        assertFalse(cases.isMissingNode());
        int confidence = Node.read(local).path("confidence_percent").intValue();
        for (Node sample : cases) {
            Node candidates = sample.path("candidate_ns");
            double[] ratios = new double[candidates.size()];
            for (int i = 0; i < ratios.length; i++) {
                ratios[i] = candidates.get(i).longValue() / (double) sample.path("baseline_ns").longValue();
            }
            assertEquals(sample.path("ratio").doubleValue(), RankStatistics.median(ratios), 1e-12);
            RankStatistics.Interval interval = RankStatistics.medianInterval(ratios, confidence);
            Node want = sample.path("interval");
            if (want.isNull()) assertNull(interval);
            else {
                assertNotNull(interval);
                assertEquals(want.get(0).doubleValue(), interval.low(), 1e-12);
                assertEquals(want.get(1).doubleValue(), interval.high(), 1e-12);
            }
        }
    }
    static void wideExactCutoffVectorsPinOrderStatisticEndpoints() {
        int[][] vectors = {
            {64, 95, 23, 40}, {65, 99, 21, 43}, {127, 95, 51, 75},
            {128, 95, 52, 75}, {256, 99, 106, 149}, {1000, 95, 468, 531},
            {10000, 50, 4965, 5034}, {10000, 95, 4901, 5098},
            {10000, 99, 4870, 5129},
        };
        for (int[] vector : vectors) {
            double[] sample = new double[vector[0]];
            for (int i = 0; i < sample.length; i++) sample[i] = i;
            RankStatistics.Interval interval = RankStatistics.medianInterval(sample, vector[1]);
            assertNotNull(interval);
            assertEquals(vector[2], interval.low());
            assertEquals(vector[3], interval.high());
        }
    }
}
