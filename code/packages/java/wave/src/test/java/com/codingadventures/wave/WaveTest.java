package com.codingadventures.wave;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

public final class WaveTest {

    private WaveTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "construction", WaveTest::construction);
        add(suite, "constructionWithPhase", WaveTest::constructionWithPhase);
        add(suite, "period", WaveTest::period);
        add(suite, "angularFrequency", WaveTest::angularFrequency);
        add(suite, "zeroCrossing", WaveTest::zeroCrossing);
        add(suite, "peak", WaveTest::peak);
        add(suite, "periodicity", WaveTest::periodicity);
        add(suite, "phaseShift", WaveTest::phaseShift);
        add(suite, "trough", WaveTest::trough);
        add(suite, "zeroAmplitude", WaveTest::zeroAmplitude);
        add(suite, "oppositePhase", WaveTest::oppositePhase);
        add(suite, "negativeAmplitudeThrows", WaveTest::negativeAmplitudeThrows);
        add(suite, "zeroFrequencyThrows", WaveTest::zeroFrequencyThrows);
        add(suite, "nonFiniteAndOverflowingParametersThrow", WaveTest::nonFiniteAndOverflowingParametersThrow);
        add(suite, "nonFiniteTimeThrows", WaveTest::nonFiniteTimeThrows);
        add(suite, "extremeFiniteEvaluationStaysAmplitudeBounded", WaveTest::extremeFiniteEvaluationStaysAmplitudeBounded);
        add(suite, "highFrequency", WaveTest::highFrequency);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Body body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            } catch (Exception e) {
                return Verdict.fail(FailureIds.PANIC, e.toString());
            }
        });
    }

    private static final double EPS = 1e-10;

    /** JUnit's assertEquals(expected, actual, delta): |actual - expected| <= delta. */
    private static void expectNear(double actual, double expected, double delta) {
        expect(Math.abs(actual - expected) <= delta).toBeTrue();
    }

    static void construction() throws Exception {
        Wave w = new Wave(1.0, 440.0);
        expect(w.getAmplitude()).toBe(1.0);
        expect(w.getFrequency()).toBe(440.0);
        expect(w.getPhase()).toBe(0.0);
    }

    static void constructionWithPhase() throws Exception {
        Wave w = new Wave(2.0, 100.0, Math.PI / 2);
        expectNear(w.getPhase(), Math.PI / 2, EPS);
    }

    static void period() throws Exception {
        expectNear(new Wave(1.0, 4.0).period(), 0.25, EPS);
    }

    static void angularFrequency() throws Exception {
        expectNear(new Wave(1.0, 1.0).angularFrequency(), 2 * Math.PI, EPS);
    }

    static void zeroCrossing() throws Exception {
        expectNear(new Wave(1.0, 1.0).evaluate(0.0), 0.0, EPS);
    }

    static void peak() throws Exception {
        expectNear(new Wave(3.0, 1.0).evaluate(0.25), 3.0, 1e-9);
    }

    static void periodicity() throws Exception {
        Wave w = new Wave(2.0, 5.0);
        double t = 0.123;
        expectNear(w.evaluate(t + w.period()), w.evaluate(t), 1e-9);
    }

    static void phaseShift() throws Exception {
        expectNear(new Wave(1.0, 1.0, Math.PI / 2).evaluate(0.0), 1.0, 1e-9);
    }

    static void trough() throws Exception {
        expectNear(new Wave(2.0, 1.0).evaluate(0.75), -2.0, 1e-9);
    }

    static void zeroAmplitude() throws Exception {
        expectNear(new Wave(0.0, 1.0).evaluate(0.5), 0.0, EPS);
        expect(new Wave(0.0, 1e300, Math.PI / 2).evaluate(Double.MAX_VALUE)).toBe(0.0);
    }

    static void oppositePhase() throws Exception {
        Wave w1 = new Wave(1.0, 1.0, 0.0);
        Wave w2 = new Wave(1.0, 1.0, Math.PI);
        expectNear(w1.evaluate(0.3) + w2.evaluate(0.3), 0.0, 1e-9);
    }

    static void negativeAmplitudeThrows() throws Exception {
        expectThrown(() -> new Wave(-1.0, 1.0)).toThrow(IllegalArgumentException.class);
    }

    static void zeroFrequencyThrows() throws Exception {
        expectThrown(() -> new Wave(1.0, 0.0)).toThrow(IllegalArgumentException.class);
    }

    static void nonFiniteAndOverflowingParametersThrow() throws Exception {
        expectThrown(() -> new Wave(Double.NaN, 1.0)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new Wave(Double.POSITIVE_INFINITY, 1.0)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new Wave(1.0, Double.NaN)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new Wave(1.0, Double.POSITIVE_INFINITY)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new Wave(1.0, Double.MAX_VALUE)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new Wave(1.0, 1.0, Double.NaN)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> new Wave(1.0, 1.0, Double.POSITIVE_INFINITY)).toThrow(IllegalArgumentException.class);
    }

    static void nonFiniteTimeThrows() throws Exception {
        Wave wave = new Wave(1.0, 1.0);
        expectThrown(() -> wave.evaluate(Double.NaN)).toThrow(IllegalArgumentException.class);
        expectThrown(() -> wave.evaluate(Double.POSITIVE_INFINITY)).toThrow(IllegalArgumentException.class);
    }

    static void extremeFiniteEvaluationStaysAmplitudeBounded() throws Exception {
        Wave wave = new Wave(Double.MAX_VALUE, 1e300, Math.PI / 2);
        double value = wave.evaluate(Double.MAX_VALUE);
        expect(Double.isFinite(value)).toBeTrue();
        expect(Math.abs(value) <= wave.getAmplitude()).toBeTrue();
    }

    static void highFrequency() throws Exception {
        Wave w = new Wave(1.0, 1000.0);
        expectNear(w.period(), 0.001, EPS);
        expectNear(w.evaluate(0.00025), 1.0, 1e-8);
    }
}
