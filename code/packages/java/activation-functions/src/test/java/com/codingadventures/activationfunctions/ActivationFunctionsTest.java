package com.codingadventures.activationfunctions;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

public final class ActivationFunctionsTest {

    private static final double EPS = 1e-10;

    private ActivationFunctionsTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "linearNegative", ActivationFunctionsTest::linearNegative);
        add(suite, "linearZero", ActivationFunctionsTest::linearZero);
        add(suite, "linearPositive", ActivationFunctionsTest::linearPositive);
        add(suite, "linearDerivEverywhere", ActivationFunctionsTest::linearDerivEverywhere);

        add(suite, "sigmoidAtZero", ActivationFunctionsTest::sigmoidAtZero);
        add(suite, "sigmoidPositive", ActivationFunctionsTest::sigmoidPositive);
        add(suite, "sigmoidNegative", ActivationFunctionsTest::sigmoidNegative);
        add(suite, "sigmoidLargePositive", ActivationFunctionsTest::sigmoidLargePositive);
        add(suite, "sigmoidOverflowNeg", ActivationFunctionsTest::sigmoidOverflowNeg);
        add(suite, "sigmoidOverflowPos", ActivationFunctionsTest::sigmoidOverflowPos);
        add(suite, "sigmoidSymmetry", ActivationFunctionsTest::sigmoidSymmetry);
        add(suite, "sigmoidRange", ActivationFunctionsTest::sigmoidRange);

        add(suite, "sigmoidDerivAtZero", ActivationFunctionsTest::sigmoidDerivAtZero);
        add(suite, "sigmoidDerivAtOne", ActivationFunctionsTest::sigmoidDerivAtOne);
        add(suite, "sigmoidDerivSaturated", ActivationFunctionsTest::sigmoidDerivSaturated);
        add(suite, "sigmoidDerivNonNegative", ActivationFunctionsTest::sigmoidDerivNonNegative);

        add(suite, "reluPositive", ActivationFunctionsTest::reluPositive);
        add(suite, "reluNegative", ActivationFunctionsTest::reluNegative);
        add(suite, "reluZero", ActivationFunctionsTest::reluZero);
        add(suite, "reluIdempotence", ActivationFunctionsTest::reluIdempotence);

        add(suite, "reluDerivPositive", ActivationFunctionsTest::reluDerivPositive);
        add(suite, "reluDerivNegative", ActivationFunctionsTest::reluDerivNegative);
        add(suite, "reluDerivZero", ActivationFunctionsTest::reluDerivZero);

        add(suite, "leakyReluPositive", ActivationFunctionsTest::leakyReluPositive);
        add(suite, "leakyReluNegative", ActivationFunctionsTest::leakyReluNegative);
        add(suite, "leakyReluZero", ActivationFunctionsTest::leakyReluZero);
        add(suite, "leakyReluDerivPositive", ActivationFunctionsTest::leakyReluDerivPositive);
        add(suite, "leakyReluDerivNegative", ActivationFunctionsTest::leakyReluDerivNegative);
        add(suite, "leakyReluDerivZero", ActivationFunctionsTest::leakyReluDerivZero);

        add(suite, "tanhAtZero", ActivationFunctionsTest::tanhAtZero);
        add(suite, "tanhPositive", ActivationFunctionsTest::tanhPositive);
        add(suite, "tanhNegative", ActivationFunctionsTest::tanhNegative);
        add(suite, "tanhOddSymmetry", ActivationFunctionsTest::tanhOddSymmetry);
        add(suite, "tanhRange", ActivationFunctionsTest::tanhRange);

        add(suite, "tanhDerivAtZero", ActivationFunctionsTest::tanhDerivAtZero);
        add(suite, "tanhDerivAtOne", ActivationFunctionsTest::tanhDerivAtOne);

        add(suite, "softplusAtZero", ActivationFunctionsTest::softplusAtZero);
        add(suite, "softplusPositive", ActivationFunctionsTest::softplusPositive);
        add(suite, "softplusNegative", ActivationFunctionsTest::softplusNegative);
        add(suite, "softplusLargePositiveStable", ActivationFunctionsTest::softplusLargePositiveStable);
        add(suite, "softplusDerivativeEqualsSigmoid", ActivationFunctionsTest::softplusDerivativeEqualsSigmoid);
        add(suite, "tanhDerivNonNegative", ActivationFunctionsTest::tanhDerivNonNegative);

        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Runnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            }
        });
    }

    private static void assertClose(double expected, double actual, double eps) {
        expect(Double.isFinite(actual)).toBeTrue();
        expect(Math.abs(actual - expected)).toBeLessThanOrEqual(eps);
    }

    // ========================================================================
    // Linear Tests
    // ========================================================================

    static void linearNegative() { assertClose(-3.0, ActivationFunctions.linear(-3.0), EPS); }
    static void linearZero() { assertClose(0.0, ActivationFunctions.linear(0.0), EPS); }
    static void linearPositive() { assertClose(5.0, ActivationFunctions.linear(5.0), EPS); }
    static void linearDerivEverywhere() {
        assertClose(1.0, ActivationFunctions.linearDerivative(-3.0), EPS);
        assertClose(1.0, ActivationFunctions.linearDerivative(0.0), EPS);
        assertClose(1.0, ActivationFunctions.linearDerivative(5.0), EPS);
    }

    // ========================================================================
    // Sigmoid Tests
    // ========================================================================

    static void sigmoidAtZero() { assertClose(0.5, ActivationFunctions.sigmoid(0.0), EPS); }
    static void sigmoidPositive() { assertClose(0.7310585786300049, ActivationFunctions.sigmoid(1.0), EPS); }
    static void sigmoidNegative() { assertClose(0.2689414213699951, ActivationFunctions.sigmoid(-1.0), EPS); }
    static void sigmoidLargePositive() { assertClose(0.9999546021312976, ActivationFunctions.sigmoid(10.0), 1e-8); }
    static void sigmoidOverflowNeg() { expect(ActivationFunctions.sigmoid(-710.0)).toBe(0.0); }
    static void sigmoidOverflowPos() { expect(ActivationFunctions.sigmoid(710.0)).toBe(1.0); }

    static void sigmoidSymmetry() {
        double[] values = {0.5, 1.0, 2.0, 5.0, 10.0};
        for (double x : values) {
            assertClose(
                ActivationFunctions.sigmoid(-x),
                1.0 - ActivationFunctions.sigmoid(x),
                EPS);
        }
    }

    static void sigmoidRange() {
        double[] values = {-100, -10, -1, 0, 1, 10, 100};
        for (double x : values) {
            double s = ActivationFunctions.sigmoid(x);
            expect(s >= 0.0 && s <= 1.0).toBeTrue();
        }
    }

    // ========================================================================
    // Sigmoid Derivative Tests
    // ========================================================================

    static void sigmoidDerivAtZero() { assertClose(0.25, ActivationFunctions.sigmoidDerivative(0.0), EPS); }
    static void sigmoidDerivAtOne() { assertClose(0.19661193324148185, ActivationFunctions.sigmoidDerivative(1.0), EPS); }
    static void sigmoidDerivSaturated() { assertClose(0.0000453978, ActivationFunctions.sigmoidDerivative(10.0), 1e-8); }

    static void sigmoidDerivNonNegative() {
        double[] values = {-10, -1, 0, 1, 10};
        for (double x : values) {
            expect(ActivationFunctions.sigmoidDerivative(x)).toBeGreaterThanOrEqual(0.0);
        }
    }

    // ========================================================================
    // ReLU Tests
    // ========================================================================

    static void reluPositive() { expect(ActivationFunctions.relu(5.0)).toBe(5.0); }
    static void reluNegative() { expect(ActivationFunctions.relu(-3.0)).toBe(0.0); }
    static void reluZero() { expect(ActivationFunctions.relu(0.0)).toBe(0.0); }

    static void reluIdempotence() {
        double[] values = {-5, -1, 0, 1, 5};
        for (double x : values) {
            double r = ActivationFunctions.relu(x);
            assertClose(r, ActivationFunctions.relu(r), EPS);
        }
    }

    // ========================================================================
    // ReLU Derivative Tests
    // ========================================================================

    static void reluDerivPositive() { expect(ActivationFunctions.reluDerivative(5.0)).toBe(1.0); }
    static void reluDerivNegative() { expect(ActivationFunctions.reluDerivative(-3.0)).toBe(0.0); }
    static void reluDerivZero() { expect(ActivationFunctions.reluDerivative(0.0)).toBe(0.0); }

    // ========================================================================
    // Leaky ReLU Tests
    // ========================================================================

    static void leakyReluPositive() { assertClose(5.0, ActivationFunctions.leakyRelu(5.0), EPS); }
    static void leakyReluNegative() { assertClose(-0.03, ActivationFunctions.leakyRelu(-3.0), EPS); }
    static void leakyReluZero() { assertClose(0.0, ActivationFunctions.leakyRelu(0.0), EPS); }
    static void leakyReluDerivPositive() { assertClose(1.0, ActivationFunctions.leakyReluDerivative(5.0), EPS); }
    static void leakyReluDerivNegative() { assertClose(0.01, ActivationFunctions.leakyReluDerivative(-3.0), EPS); }
    static void leakyReluDerivZero() { assertClose(0.01, ActivationFunctions.leakyReluDerivative(0.0), EPS); }

    // ========================================================================
    // Tanh Tests
    // ========================================================================

    static void tanhAtZero() { assertClose(0.0, ActivationFunctions.tanh(0.0), EPS); }
    static void tanhPositive() { assertClose(0.7615941559557649, ActivationFunctions.tanh(1.0), EPS); }
    static void tanhNegative() { assertClose(-0.7615941559557649, ActivationFunctions.tanh(-1.0), EPS); }

    static void tanhOddSymmetry() {
        double[] values = {0.5, 1.0, 2.0, 5.0};
        for (double x : values) {
            assertClose(
                ActivationFunctions.tanh(-x),
                -ActivationFunctions.tanh(x),
                EPS);
        }
    }

    static void tanhRange() {
        double[] values = {-100, -10, -1, 0, 1, 10, 100};
        for (double x : values) {
            double t = ActivationFunctions.tanh(x);
            expect(t >= -1.0 && t <= 1.0).toBeTrue();
        }
    }

    // ========================================================================
    // Tanh Derivative Tests
    // ========================================================================

    static void tanhDerivAtZero() { assertClose(1.0, ActivationFunctions.tanhDerivative(0.0), EPS); }
    static void tanhDerivAtOne() { assertClose(0.4199743416140261, ActivationFunctions.tanhDerivative(1.0), EPS); }

    // ========================================================================
    // Softplus Tests
    // ========================================================================

    static void softplusAtZero() { assertClose(0.6931471805599453, ActivationFunctions.softplus(0.0), EPS); }
    static void softplusPositive() { assertClose(1.3132616875182228, ActivationFunctions.softplus(1.0), EPS); }
    static void softplusNegative() { assertClose(0.31326168751822286, ActivationFunctions.softplus(-1.0), EPS); }
    static void softplusLargePositiveStable() { expect(ActivationFunctions.softplus(1000.0)).toBeGreaterThan(999.0); }
    static void softplusDerivativeEqualsSigmoid() {
        assertClose(0.5, ActivationFunctions.softplusDerivative(0.0), EPS);
        assertClose(ActivationFunctions.sigmoid(1.0), ActivationFunctions.softplusDerivative(1.0), EPS);
        assertClose(ActivationFunctions.sigmoid(-1.0), ActivationFunctions.softplusDerivative(-1.0), EPS);
    }

    static void tanhDerivNonNegative() {
        double[] values = {-10, -1, 0, 1, 10};
        for (double x : values) {
            expect(ActivationFunctions.tanhDerivative(x)).toBeGreaterThanOrEqual(0.0);
        }
    }
}
