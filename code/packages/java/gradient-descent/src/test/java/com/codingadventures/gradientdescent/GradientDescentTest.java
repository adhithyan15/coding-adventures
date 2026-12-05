package com.codingadventures.gradientdescent;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;
import java.util.SplittableRandom;

public final class GradientDescentTest {

    private static final double TOLERANCE = 1e-12;

    private GradientDescentTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "specParityVector", GradientDescentTest::specParityVector);
        test(suite, "dyadicWitnessIsExact", GradientDescentTest::dyadicWitnessIsExact);
        test(suite, "singleElementAndZeroLearningRate", GradientDescentTest::singleElementAndZeroLearningRate);
        test(suite, "negativeLearningRateIsGradientAscent", GradientDescentTest::negativeLearningRateIsGradientAscent);
        test(suite, "returnsFreshArrayAndDoesNotMutateInputs", GradientDescentTest::returnsFreshArrayAndDoesNotMutateInputs);
        test(suite, "subnormalAndSignedZeroInputsAreFinite", GradientDescentTest::subnormalAndSignedZeroInputsAreFinite);
        test(suite, "errorCodesCarryContractIdsAndMessages", GradientDescentTest::errorCodesCarryContractIdsAndMessages);
        test(suite, "exceptionRejectsNullCode", GradientDescentTest::exceptionRejectsNullCode);
        test(suite, "constantsAndPlaceholders", GradientDescentTest::constantsAndPlaceholders);
        test(suite, "eachRuleFiresInIsolation", GradientDescentTest::eachRuleFiresInIsolation);

        test(suite, "ValidationPrecedence/nullBeatsMismatch", ValidationPrecedence::nullBeatsMismatch);
        test(suite, "ValidationPrecedence/mismatchBeatsEmpty", ValidationPrecedence::mismatchBeatsEmpty);
        test(suite, "ValidationPrecedence/emptyBeatsNonFiniteLearningRate", ValidationPrecedence::emptyBeatsNonFiniteLearningRate);
        test(suite, "ValidationPrecedence/mismatchBeatsTooLarge", ValidationPrecedence::mismatchBeatsTooLarge);
        test(suite, "ValidationPrecedence/tooLargeBeatsNonFiniteLearningRate", ValidationPrecedence::tooLargeBeatsNonFiniteLearningRate);
        test(suite, "ValidationPrecedence/tooLargeBeatsNonFiniteInput", ValidationPrecedence::tooLargeBeatsNonFiniteInput);
        test(suite, "ValidationPrecedence/nonFiniteLearningRateBeatsNonFiniteInput", ValidationPrecedence::nonFiniteLearningRateBeatsNonFiniteInput);
        test(suite, "ValidationPrecedence/nonFiniteInputBeatsOverflowEvenWhenOverflowComesFirst", ValidationPrecedence::nonFiniteInputBeatsOverflowEvenWhenOverflowComesFirst);

        test(suite, "ResourceCeiling/oneOverTheLimitIsRejected", ResourceCeiling::oneOverTheLimitIsRejected);
        test(suite, "ResourceCeiling/exactlyTheLimitIsAccepted", ResourceCeiling::exactlyTheLimitIsAccepted);

        test(suite, "NumericPoisoning/nonFiniteWeightsRejected", NumericPoisoning::nonFiniteWeightsRejected);
        test(suite, "NumericPoisoning/nonFiniteGradientsRejected", NumericPoisoning::nonFiniteGradientsRejected);
        test(suite, "NumericPoisoning/nonFiniteLearningRateRejected", NumericPoisoning::nonFiniteLearningRateRejected);
        test(suite, "NumericPoisoning/additionOverflowRefused", NumericPoisoning::additionOverflowRefused);
        test(suite, "NumericPoisoning/negativeOverflowRefused", NumericPoisoning::negativeOverflowRefused);
        test(suite, "NumericPoisoning/stepOverflowRefused", NumericPoisoning::stepOverflowRefused);

        test(suite, "AliasSafety/sameArrayForWeightsAndGradients", AliasSafety::sameArrayForWeightsAndGradients);
        test(suite, "AliasSafety/outputAndInputsAreIndependentAfterReturn", AliasSafety::outputAndInputsAreIndependentAfterReturn);

        test(suite, "PayloadBlind/mismatchIsBlind", PayloadBlind::mismatchIsBlind);
        test(suite, "PayloadBlind/nonFiniteLearningRateIsBlind", PayloadBlind::nonFiniteLearningRateIsBlind);
        test(suite, "PayloadBlind/nonFiniteInputIsBlind", PayloadBlind::nonFiniteInputIsBlind);
        test(suite, "PayloadBlind/overflowIsBlind", PayloadBlind::overflowIsBlind);
        test(suite, "PayloadBlind/allMessagesAreStaticAndDigitFree", PayloadBlind::allMessagesAreStaticAndDigitFree);

        test(suite, "dyadicMultiStepLinearity", GradientDescentTest::dyadicMultiStepLinearity);
        test(suite, "adversarialMutationFuzz", GradientDescentTest::adversarialMutationFuzz);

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

    private static <T extends Throwable> T expectThrows(Class<T> type, Expect.ThrowingRunnable action) {
        Throwable caught = null;
        try {
            action.run();
        } catch (Throwable t) {
            caught = t;
        }
        if (caught == null) {
            throw new BootstrapAssertionError("expected " + type.getName() + ", nothing thrown");
        }
        if (!type.isInstance(caught)) {
            throw new BootstrapAssertionError(
                    "expected " + type.getName() + ", got " + caught.getClass().getName());
        }
        return type.cast(caught);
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

    private static InvalidGradientDescentInputException expectError(
            GradientDescentErrorCode expected, double[] weights, double[] gradients, double lr) {
        InvalidGradientDescentInputException e = expectThrows(
                InvalidGradientDescentInputException.class,
                () -> GradientDescent.sgd(weights, gradients, lr));
        expect(e.getCode()).toBeSameAs(expected);
        expect(e.getErrorId()).toBe(expected.getErrorId());
        expect(e.getMessage()).toBe(expected.getMessage());
        return e;
    }

    private static double[] filled(int length, double value) {
        double[] values = new double[length];
        Arrays.fill(values, value);
        return values;
    }

    // ------------------------------------------------------------------ basics

    static void specParityVector() {
        double[] w = {1.0, -0.5, 2.0};
        double[] g = {0.1, -0.2, 0.0};
        double lr = 0.1;
        double[] result = GradientDescent.sgd(w, g, lr);
        assertDoubleArrayEquals(new double[] {0.99, -0.48, 2.0}, result, TOLERANCE);
        for (int i = 0; i < w.length; i++) {
            double step = lr * g[i];
            double reference = w[i] - step;
            expect(Double.doubleToRawLongBits(result[i]))
                    .toBe(Double.doubleToRawLongBits(reference));
        }
    }

    static void dyadicWitnessIsExact() {
        double[] result = GradientDescent.sgd(
                new double[] {1.0, -0.5, 2.0}, new double[] {0.5, -0.25, 0.0}, 0.5);
        assertDoubleArrayEquals(new double[] {0.75, -0.375, 2.0}, result, 0.0);
    }

    static void singleElementAndZeroLearningRate() {
        assertDoubleArrayEquals(new double[] {3.0}, GradientDescent.sgd(
                new double[] {3.0}, new double[] {100.0}, 0.0), 0.0);
    }

    static void negativeLearningRateIsGradientAscent() {
        assertDoubleArrayEquals(new double[] {2.0}, GradientDescent.sgd(
                new double[] {1.0}, new double[] {1.0}, -1.0), 0.0);
    }

    static void returnsFreshArrayAndDoesNotMutateInputs() {
        double[] w = {1.0, 2.0};
        double[] g = {0.5, 0.5};
        double[] result = GradientDescent.sgd(w, g, 1.0);
        expect(result).not().toBeSameAs(w);
        expect(result).not().toBeSameAs(g);
        assertDoubleArrayEquals(new double[] {1.0, 2.0}, w, 0.0);
        assertDoubleArrayEquals(new double[] {0.5, 0.5}, g, 0.0);
        assertDoubleArrayEquals(new double[] {0.5, 1.5}, result, 0.0);
    }

    static void subnormalAndSignedZeroInputsAreFinite() {
        double[] result = GradientDescent.sgd(
                new double[] {Double.MIN_VALUE, -0.0}, new double[] {-0.0, Double.MIN_VALUE}, 1.0);
        assertClose(Double.MIN_VALUE, result[0], 0.0);
        assertClose(-Double.MIN_VALUE, result[1], 0.0);
    }

    // --------------------------------------------------------- error plumbing

    static void errorCodesCarryContractIdsAndMessages() {
        String[][] table = {
            {"NULL_INPUT", "null-input", "weights and gradients must not be null"},
            {"LENGTH_MISMATCH", "length-mismatch", "weights and gradients must have the same length"},
            {"EMPTY_INPUT", "empty-input", "weights and gradients must not be empty"},
            {"INPUT_TOO_LARGE", "input-too-large", "input vectors exceed the maximum supported length"},
            {"NON_FINITE_LEARNING_RATE", "non-finite-learning-rate", "learning rate must be a finite number"},
            {"NON_FINITE_INPUT", "non-finite-input", "weights and gradients must be finite numbers"},
            {"NUMERIC_OVERFLOW", "numeric-overflow", "updated weight is not a finite number"},
        };
        expect(GradientDescentErrorCode.values().length).toBe(table.length);
        for (String[] row : table) {
            GradientDescentErrorCode code = GradientDescentErrorCode.valueOf(row[0]);
            expect(code.getErrorId()).toBe(row[1]);
            expect(code.getMessage()).toBe(row[2]);
            InvalidGradientDescentInputException e = new InvalidGradientDescentInputException(code);
            expect(e.getCode()).toBeSameAs(code);
            expect(e.getErrorId()).toBe(row[1]);
            expect(e.getMessage()).toBe(row[2]);
            expect(e).toBeInstanceOf(IllegalArgumentException.class);
        }
    }

    static void exceptionRejectsNullCode() {
        expectThrown(() -> new InvalidGradientDescentInputException(null))
                .toThrow(NullPointerException.class);
    }

    static void constantsAndPlaceholders() {
        expect(GradientDescentConstants.VERSION).toBe("0.1.0");
        expect(GradientDescentConstants.MAX_VECTOR_LENGTH).toBe(1_048_576);
        expect(GradientDescentMessages.REDACTED_PLACEHOLDER).toBe("<redacted>");
        expect(GradientDescentMessages.INVALID_PLACEHOLDER).toBe("<invalid>");
    }

    static void eachRuleFiresInIsolation() {
        expectError(GradientDescentErrorCode.NULL_INPUT, null, new double[] {1.0}, 0.1);
        expectError(GradientDescentErrorCode.NULL_INPUT, new double[] {1.0}, null, 0.1);
        expectError(GradientDescentErrorCode.NULL_INPUT, null, null, 0.1);
        expectError(GradientDescentErrorCode.LENGTH_MISMATCH,
                new double[] {1.0, 2.0}, new double[] {1.0}, 0.1);
        expectError(GradientDescentErrorCode.EMPTY_INPUT, new double[0], new double[0], 0.1);
        expectError(GradientDescentErrorCode.NON_FINITE_LEARNING_RATE,
                new double[] {1.0}, new double[] {1.0}, Double.NaN);
        expectError(GradientDescentErrorCode.NON_FINITE_INPUT,
                new double[] {Double.NaN}, new double[] {1.0}, 0.1);
        expectError(GradientDescentErrorCode.NUMERIC_OVERFLOW,
                new double[] {1e308}, new double[] {-1e308}, 1.0);
    }

    // ============================================================ 5-class showcase

    /** Class 1: validation precedence, one test per adjacent pair of rules. */
    static final class ValidationPrecedence {
        private ValidationPrecedence() {}

        static void nullBeatsMismatch() {
            expectError(GradientDescentErrorCode.NULL_INPUT, null, new double[] {1.0, 2.0}, Double.NaN);
            expectError(GradientDescentErrorCode.NULL_INPUT, new double[0], null, Double.NaN);
        }

        static void mismatchBeatsEmpty() {
            expectError(GradientDescentErrorCode.LENGTH_MISMATCH, new double[0], new double[] {1.0}, 0.1);
            expectError(GradientDescentErrorCode.LENGTH_MISMATCH, new double[] {1.0}, new double[0], 0.1);
        }

        static void emptyBeatsNonFiniteLearningRate() {
            expectError(GradientDescentErrorCode.EMPTY_INPUT, new double[0], new double[0], Double.NaN);
        }

        static void mismatchBeatsTooLarge() {
            expectError(GradientDescentErrorCode.LENGTH_MISMATCH,
                    new double[GradientDescentConstants.MAX_VECTOR_LENGTH + 1], new double[1], 0.1);
        }

        static void tooLargeBeatsNonFiniteLearningRate() {
            int n = GradientDescentConstants.MAX_VECTOR_LENGTH + 1;
            expectError(GradientDescentErrorCode.INPUT_TOO_LARGE, new double[n], new double[n], Double.NaN);
        }

        static void tooLargeBeatsNonFiniteInput() {
            int n = GradientDescentConstants.MAX_VECTOR_LENGTH + 1;
            expectError(GradientDescentErrorCode.INPUT_TOO_LARGE,
                    filled(n, Double.NaN), filled(n, Double.POSITIVE_INFINITY), 0.1);
        }

        static void nonFiniteLearningRateBeatsNonFiniteInput() {
            expectError(GradientDescentErrorCode.NON_FINITE_LEARNING_RATE,
                    new double[] {Double.NaN}, new double[] {Double.NaN}, Double.NaN);
        }

        static void nonFiniteInputBeatsOverflowEvenWhenOverflowComesFirst() {
            // Element 0 would overflow; element 1 is NaN. The full pre-pass must
            // report the NaN, proving no arithmetic ran before validation finished.
            expectError(GradientDescentErrorCode.NON_FINITE_INPUT,
                    new double[] {1e308, 1.0}, new double[] {-1e308, Double.NaN}, 1.0);
        }
    }

    /** Class 2: CWE-400 resource ceiling. */
    static final class ResourceCeiling {
        private ResourceCeiling() {}

        static void oneOverTheLimitIsRejected() {
            int n = GradientDescentConstants.MAX_VECTOR_LENGTH + 1;
            expect(n).toBe(1_048_577);
            expectError(GradientDescentErrorCode.INPUT_TOO_LARGE, new double[n], new double[n], 0.1);
        }

        static void exactlyTheLimitIsAccepted() {
            int n = GradientDescentConstants.MAX_VECTOR_LENGTH;
            expect(n).toBe(1_048_576);
            double[] result = GradientDescent.sgd(filled(n, 1.0), filled(n, 0.5), 0.5);
            expect(result.length).toBe(n);
            assertClose(0.75, result[0], 0.0);
            assertClose(0.75, result[n - 1], 0.0);
        }
    }

    /** Class 3: CWE-682 numeric poisoning and overflow refusal. */
    static final class NumericPoisoning {
        private static final double[] SPECIALS = {
            Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY
        };

        private NumericPoisoning() {}

        static void nonFiniteWeightsRejected() {
            for (double s : SPECIALS) {
                expectError(GradientDescentErrorCode.NON_FINITE_INPUT,
                        new double[] {1.0, s}, new double[] {0.1, 0.1}, 0.1);
            }
        }

        static void nonFiniteGradientsRejected() {
            for (double s : SPECIALS) {
                expectError(GradientDescentErrorCode.NON_FINITE_INPUT,
                        new double[] {1.0, 1.0}, new double[] {0.1, s}, 0.1);
            }
        }

        static void nonFiniteLearningRateRejected() {
            for (double s : SPECIALS) {
                expectError(GradientDescentErrorCode.NON_FINITE_LEARNING_RATE,
                        new double[] {1.0}, new double[] {0.1}, s);
            }
        }

        static void additionOverflowRefused() {
            // 1e308 - (-1.0 * 1e308) = 2e308 = +Inf
            expectError(GradientDescentErrorCode.NUMERIC_OVERFLOW,
                    new double[] {0.0, 1e308}, new double[] {0.0, -1e308}, 1.0);
        }

        static void negativeOverflowRefused() {
            expectError(GradientDescentErrorCode.NUMERIC_OVERFLOW,
                    new double[] {-1e308}, new double[] {1e308}, 1.0);
        }

        static void stepOverflowRefused() {
            // lr * g alone overflows even though w, g and lr are all finite.
            expectError(GradientDescentErrorCode.NUMERIC_OVERFLOW,
                    new double[] {0.0}, new double[] {1e308}, 1e10);
        }
    }

    /** Class 4: alias safety and purity. */
    static final class AliasSafety {
        private AliasSafety() {}

        static void sameArrayForWeightsAndGradients() {
            double[] x = {1.0, -2.0, 4.0};
            double[] result = GradientDescent.sgd(x, x, 0.5);
            assertDoubleArrayEquals(new double[] {0.5, -1.0, 2.0}, result, 0.0);
            assertDoubleArrayEquals(new double[] {1.0, -2.0, 4.0}, x, 0.0);
            expect(result).not().toBeSameAs(x);
        }

        static void outputAndInputsAreIndependentAfterReturn() {
            double[] w = {1.0, 2.0};
            double[] g = {1.0, 1.0};
            double[] result = GradientDescent.sgd(w, g, 0.5);
            result[0] = 99.0;
            assertClose(1.0, w[0], 0.0);
            assertClose(1.0, g[0], 0.0);
            w[1] = -99.0;
            g[1] = -99.0;
            assertClose(1.5, result[1], 0.0);
        }
    }

    /** Class 5: CWE-209 payload-blind errors. */
    static final class PayloadBlind {
        private static final double SENTINEL_WEIGHT = 13371337.0;
        private static final double SENTINEL_LR = 0.4242;
        private static final int SENTINEL_LENGTH = 7;

        private PayloadBlind() {}

        private static void assertBlind(InvalidGradientDescentInputException e) {
            String[] forbidden = {
                String.valueOf(SENTINEL_WEIGHT), "13371337", String.valueOf(SENTINEL_LR), "4242",
                String.valueOf(SENTINEL_LENGTH), String.valueOf(SENTINEL_LENGTH - 1),
                "NaN", "Infinity",
            };
            String[] surfaces = {e.getMessage(), e.getLocalizedMessage(), e.toString(), e.getErrorId()};
            for (String surface : surfaces) {
                for (String f : forbidden) {
                    expect(surface.contains(f)).toBeFalse();
                }
            }
        }

        private static double[] sentinelWeights() {
            double[] w = filled(SENTINEL_LENGTH, 1.0);
            w[3] = SENTINEL_WEIGHT;
            return w;
        }

        static void mismatchIsBlind() {
            assertBlind(expectError(GradientDescentErrorCode.LENGTH_MISMATCH,
                    sentinelWeights(), filled(SENTINEL_LENGTH - 1, 0.1), SENTINEL_LR));
        }

        static void nonFiniteLearningRateIsBlind() {
            assertBlind(expectError(GradientDescentErrorCode.NON_FINITE_LEARNING_RATE,
                    sentinelWeights(), filled(SENTINEL_LENGTH, 0.1), Double.NaN));
        }

        static void nonFiniteInputIsBlind() {
            double[] g = filled(SENTINEL_LENGTH, 0.1);
            g[SENTINEL_LENGTH - 1] = Double.POSITIVE_INFINITY;
            assertBlind(expectError(GradientDescentErrorCode.NON_FINITE_INPUT,
                    sentinelWeights(), g, SENTINEL_LR));
        }

        static void overflowIsBlind() {
            double[] w = sentinelWeights();
            double[] g = filled(SENTINEL_LENGTH, 0.1);
            w[SENTINEL_LENGTH - 1] = Double.MAX_VALUE;
            g[SENTINEL_LENGTH - 1] = -Double.MAX_VALUE;
            assertBlind(expectError(GradientDescentErrorCode.NUMERIC_OVERFLOW, w, g, SENTINEL_LR));
        }

        static void allMessagesAreStaticAndDigitFree() {
            for (GradientDescentErrorCode code : GradientDescentErrorCode.values()) {
                expect(code.getMessage().matches(".*\\d.*")).toBeFalse();
            }
        }
    }

    // ===================================================== property and fuzz

    static void dyadicMultiStepLinearity() {
        // Small dyadic values (k / 2^m) keep every intermediate exactly
        // representable, so two steps of size a and b must equal one step of
        // size (a + b) bit for bit.
        SplittableRandom rng = new SplittableRandom(0x4D4C3032L);
        for (int trial = 0; trial < 1_000; trial++) {
            int n = 1 + rng.nextInt(8);
            double[] w = new double[n];
            double[] g = new double[n];
            for (int i = 0; i < n; i++) {
                w[i] = (rng.nextInt(2049) - 1024) / 256.0;
                g[i] = (rng.nextInt(2049) - 1024) / 256.0;
            }
            double a = (1 + rng.nextInt(16)) / 16.0;
            double b = (1 + rng.nextInt(16)) / 16.0;
            double[] twoSteps = GradientDescent.sgd(GradientDescent.sgd(w, g, a), g, b);
            double[] oneStep = GradientDescent.sgd(w, g, a + b);
            for (int i = 0; i < n; i++) {
                expect(Double.doubleToRawLongBits(twoSteps[i]))
                        .toBe(Double.doubleToRawLongBits(oneStep[i]));
            }
        }
    }

    static void adversarialMutationFuzz() {
        double[] pool = {
            Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY, 0.0, -0.0,
            Double.MAX_VALUE, -Double.MAX_VALUE, 1e308, -1e308, Double.MIN_VALUE,
            -Double.MIN_VALUE, Double.MIN_NORMAL, 1.0, -1.0, 0.5, 1e-300,
        };
        Set<String> knownIds = new HashSet<>();
        for (GradientDescentErrorCode code : GradientDescentErrorCode.values()) {
            knownIds.add(code.getErrorId());
        }
        SplittableRandom rng = new SplittableRandom(20261115L);
        int successes = 0;
        int failures = 0;
        for (int iter = 0; iter < 10_000; iter++) {
            double[] w = randomVector(rng, pool, rng.nextInt(9));
            double[] g = rng.nextInt(4) == 0 ? randomVector(rng, pool, rng.nextInt(9))
                    : randomVector(rng, pool, w.length);
            if (rng.nextInt(50) == 0) {
                w = null;
            }
            double lr = rng.nextBoolean() ? pool[rng.nextInt(pool.length)] : rng.nextDouble() * 2.0 - 1.0;
            try {
                double[] result = GradientDescent.sgd(w, g, lr);
                expect(result.length).toBe(w.length);
                for (double v : result) {
                    expect(Double.isFinite(v)).toBeTrue();
                }
                successes++;
            } catch (InvalidGradientDescentInputException e) {
                expect(knownIds.contains(e.getErrorId())).toBeTrue();
                failures++;
            } catch (RuntimeException e) {
                throw new BootstrapAssertionError("unexpected exception type: " + e.getClass().getName());
            }
        }
        expect(successes > 0).toBeTrue();
        expect(failures > 0).toBeTrue();
    }

    private static double[] randomVector(SplittableRandom rng, double[] pool, int length) {
        double[] v = new double[length];
        for (int i = 0; i < length; i++) {
            v[i] = rng.nextInt(3) == 0 ? pool[rng.nextInt(pool.length)] : rng.nextDouble() * 10.0 - 5.0;
        }
        return v;
    }
}
