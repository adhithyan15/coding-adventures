package com.codingadventures.featurenormalization;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

public final class FeatureNormalizationTest {
    private static final double[][] ROWS = {
        {1000.0, 3.0, 1.0},
        {1500.0, 4.0, 0.0},
        {2000.0, 5.0, 1.0},
    };

    private FeatureNormalizationTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "standardScalerCentersAndScalesColumns",
                FeatureNormalizationTest::standardScalerCentersAndScalesColumns);
        test(suite, "minMaxScalerMapsColumnsToUnitRange",
                FeatureNormalizationTest::minMaxScalerMapsColumnsToUnitRange);
        test(suite, "constantColumnsMapToZero",
                FeatureNormalizationTest::constantColumnsMapToZero);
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

    private static void assertClose(double expected, double actual, double delta) {
        if (Double.isNaN(expected) && Double.isNaN(actual)) {
            return;
        }
        if (Math.abs(expected - actual) > delta || Double.isNaN(expected) || Double.isNaN(actual)) {
            throw new BootstrapAssertionError(
                    "expected " + expected + " +/- " + delta + ", got " + actual);
        }
    }

    private static void assertDoubleArrayEquals(double[] expected, double[] actual, double delta) {
        if (actual == null || expected.length != actual.length) {
            throw new BootstrapAssertionError(
                    "expected array length " + expected.length
                            + ", got " + (actual == null ? "null" : actual.length));
        }
        for (int i = 0; i < expected.length; i++) {
            assertClose(expected[i], actual[i], delta);
        }
    }

    static void standardScalerCentersAndScalesColumns() {
        FeatureNormalization.StandardScaler scaler = FeatureNormalization.fitStandardScaler(ROWS);
        assertClose(1500.0, scaler.means()[0], 1.0e-9);
        assertClose(4.0, scaler.means()[1], 1.0e-9);

        double[][] transformed = FeatureNormalization.transformStandard(ROWS, scaler);
        assertClose(-1.224744871391589, transformed[0][0], 1.0e-9);
        assertClose(0.0, transformed[1][0], 1.0e-9);
        assertClose(1.224744871391589, transformed[2][0], 1.0e-9);
    }

    static void minMaxScalerMapsColumnsToUnitRange() {
        double[][] transformed = FeatureNormalization.transformMinMax(
                ROWS, FeatureNormalization.fitMinMaxScaler(ROWS));
        assertDoubleArrayEquals(new double[] {0.0, 0.0, 1.0}, transformed[0], 1.0e-9);
        assertDoubleArrayEquals(new double[] {0.5, 0.5, 0.0}, transformed[1], 1.0e-9);
        assertDoubleArrayEquals(new double[] {1.0, 1.0, 1.0}, transformed[2], 1.0e-9);
    }

    static void constantColumnsMapToZero() {
        double[][] rows = {{1.0, 7.0}, {2.0, 7.0}};
        double[][] standard = FeatureNormalization.transformStandard(
                rows, FeatureNormalization.fitStandardScaler(rows));
        double[][] minMax = FeatureNormalization.transformMinMax(
                rows, FeatureNormalization.fitMinMaxScaler(rows));

        assertClose(0.0, standard[0][1], 1.0e-9);
        assertClose(0.0, minMax[0][1], 1.0e-9);
    }
}
