package com.codingadventures.lossfunctions;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

public final class LossFunctionsTest {

    private static final double TOL = 1e-7;

    private LossFunctionsTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "testMSEParityVector", LossFunctionsTest::testMSEParityVector);
        test(suite, "testMSEPerfectPrediction", LossFunctionsTest::testMSEPerfectPrediction);
        test(suite, "testMSESymmetry", LossFunctionsTest::testMSESymmetry);
        test(suite, "testMSEDerivative", LossFunctionsTest::testMSEDerivative);
        test(suite, "testMSEDerivativeSignConvention", LossFunctionsTest::testMSEDerivativeSignConvention);
        test(suite, "testMAEParityVector", LossFunctionsTest::testMAEParityVector);
        test(suite, "testMAEPerfectPrediction", LossFunctionsTest::testMAEPerfectPrediction);
        test(suite, "testMAEDerivative", LossFunctionsTest::testMAEDerivative);
        test(suite, "testMAEDerivativeAtZero", LossFunctionsTest::testMAEDerivativeAtZero);
        test(suite, "testBCEParityVector", LossFunctionsTest::testBCEParityVector);
        test(suite, "testBCENonNegative", LossFunctionsTest::testBCENonNegative);
        test(suite, "testBCEDerivativeFinite", LossFunctionsTest::testBCEDerivativeFinite);
        test(suite, "testBCEHandlesEdgePredictions", LossFunctionsTest::testBCEHandlesEdgePredictions);
        test(suite, "testCCEParityVector", LossFunctionsTest::testCCEParityVector);
        test(suite, "testCCEOnlyCorrectClassContributes", LossFunctionsTest::testCCEOnlyCorrectClassContributes);
        test(suite, "testCCENonNegative", LossFunctionsTest::testCCENonNegative);
        test(suite, "testCCEDerivative", LossFunctionsTest::testCCEDerivative);
        test(suite, "testCCEHandlesZeroPredictions", LossFunctionsTest::testCCEHandlesZeroPredictions);
        test(suite, "testEmptyArrayThrows", LossFunctionsTest::testEmptyArrayThrows);
        test(suite, "testMismatchedLengthThrows", LossFunctionsTest::testMismatchedLengthThrows);
        test(suite, "testSingleElementMSE", LossFunctionsTest::testSingleElementMSE);
        test(suite, "testSingleElementMAE", LossFunctionsTest::testSingleElementMAE);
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
        if (Double.isNaN(actual) || Math.abs(expected - actual) > delta) {
            throw new BootstrapAssertionError(
                    "expected " + expected + " +/- " + delta + ", got " + actual);
        }
    }

    private static void assertArrayClose(double[] expected, double[] actual, double delta) {
        if (expected.length != actual.length) {
            throw new BootstrapAssertionError(
                    "expected length " + expected.length + ", got " + actual.length);
        }
        for (int i = 0; i < expected.length; i++) {
            assertClose(expected[i], actual[i], delta);
        }
    }

    private static void testMSEParityVector() {
        double result = LossFunctions.mse(
            new double[]{1.0, 0.0, 0.0},
            new double[]{0.9, 0.1, 0.2});
        assertClose(0.02, result, TOL);
    }

    private static void testMSEPerfectPrediction() {
        double result = LossFunctions.mse(
            new double[]{1.0, 2.0, 3.0},
            new double[]{1.0, 2.0, 3.0});
        assertClose(0.0, result, TOL);
    }

    private static void testMSESymmetry() {
        double[] a = {1.0, 2.0, 3.0};
        double[] b = {1.5, 2.5, 3.5};
        assertClose(LossFunctions.mse(a, b), LossFunctions.mse(b, a), TOL);
    }

    private static void testMSEDerivative() {
        double[] grad = LossFunctions.mseDerivative(
            new double[]{1.0, 0.0, 0.0},
            new double[]{0.9, 0.1, 0.2});
        assertArrayClose(new double[]{-2.0 / 30.0, 2.0 / 30.0, 4.0 / 30.0}, grad, TOL);
    }

    private static void testMSEDerivativeSignConvention() {
        double[] grad = LossFunctions.mseDerivative(new double[]{0.0}, new double[]{1.0});
        expect(grad[0]).toBeGreaterThan(0.0);
    }

    private static void testMAEParityVector() {
        double result = LossFunctions.mae(
            new double[]{1.0, 0.0, 0.0},
            new double[]{0.9, 0.1, 0.2});
        assertClose(0.1333333333, result, TOL);
    }

    private static void testMAEPerfectPrediction() {
        double result = LossFunctions.mae(
            new double[]{1.0, 2.0, 3.0},
            new double[]{1.0, 2.0, 3.0});
        assertClose(0.0, result, TOL);
    }

    private static void testMAEDerivative() {
        double[] grad = LossFunctions.maeDerivative(
            new double[]{1.0, 0.0, 0.0},
            new double[]{0.9, 0.1, 0.2});
        assertArrayClose(new double[]{-1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0}, grad, TOL);
    }

    private static void testMAEDerivativeAtZero() {
        double[] grad = LossFunctions.maeDerivative(new double[]{1.0}, new double[]{1.0});
        assertClose(0.0, grad[0], TOL);
    }

    private static void testBCEParityVector() {
        double result = LossFunctions.bce(
            new double[]{1.0, 0.0, 1.0},
            new double[]{0.9, 0.1, 0.8});
        assertClose(0.1446215275, result, 1e-6);
    }

    private static void testBCENonNegative() {
        double result = LossFunctions.bce(
            new double[]{1.0, 0.0, 1.0},
            new double[]{0.5, 0.5, 0.5});
        expect(result).toBeGreaterThanOrEqual(0.0);
    }

    private static void testBCEDerivativeFinite() {
        double[] grad = LossFunctions.bceDerivative(
            new double[]{1.0, 0.0},
            new double[]{0.9, 0.1});
        for (double g : grad) {
            expect(Double.isNaN(g)).toBeFalse();
            expect(Double.isInfinite(g)).toBeFalse();
        }
    }

    private static void testBCEHandlesEdgePredictions() {
        double result = LossFunctions.bce(new double[]{1.0, 0.0}, new double[]{0.0, 1.0});
        expect(Double.isNaN(result)).toBeFalse();
        expect(Double.isInfinite(result)).toBeFalse();
    }

    private static void testCCEParityVector() {
        double result = LossFunctions.cce(
            new double[]{1.0, 0.0, 0.0},
            new double[]{0.8, 0.1, 0.1});
        assertClose(0.07438118, result, 1e-5);
    }

    private static void testCCEOnlyCorrectClassContributes() {
        double loss1 = LossFunctions.cce(
            new double[]{1.0, 0.0, 0.0}, new double[]{0.8, 0.1, 0.1});
        double loss2 = LossFunctions.cce(
            new double[]{1.0, 0.0, 0.0}, new double[]{0.8, 0.05, 0.15});
        assertClose(loss1, loss2, TOL);
    }

    private static void testCCENonNegative() {
        double result = LossFunctions.cce(
            new double[]{0.0, 1.0, 0.0},
            new double[]{0.1, 0.7, 0.2});
        expect(result).toBeGreaterThanOrEqual(0.0);
    }

    private static void testCCEDerivative() {
        double[] grad = LossFunctions.cceDerivative(
            new double[]{1.0, 0.0, 0.0},
            new double[]{0.8, 0.1, 0.1});
        expect(grad[0]).toBeLessThan(0.0);
        assertClose(0.0, grad[1], 1e-5);
        assertClose(0.0, grad[2], 1e-5);
    }

    private static void testCCEHandlesZeroPredictions() {
        double result = LossFunctions.cce(new double[]{1.0, 0.0}, new double[]{0.0, 1.0});
        expect(Double.isNaN(result)).toBeFalse();
        expect(Double.isInfinite(result)).toBeFalse();
    }

    private static void testEmptyArrayThrows() {
        expectThrown(() -> LossFunctions.mse(new double[]{}, new double[]{}))
            .toThrow(IllegalArgumentException.class);
    }

    private static void testMismatchedLengthThrows() {
        expectThrown(() -> LossFunctions.mse(new double[]{1.0}, new double[]{1.0, 2.0}))
            .toThrow(IllegalArgumentException.class);
    }

    private static void testSingleElementMSE() {
        assertClose(0.25, LossFunctions.mse(new double[]{1.0}, new double[]{0.5}), TOL);
    }

    private static void testSingleElementMAE() {
        assertClose(0.5, LossFunctions.mae(new double[]{1.0}, new double[]{0.5}), TOL);
    }
}
