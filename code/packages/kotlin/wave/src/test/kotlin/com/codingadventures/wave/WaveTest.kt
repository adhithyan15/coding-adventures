// Test suite for wave.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.wave

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.math.PI
import kotlin.math.abs
import kotlin.system.exitProcess

private const val EPS = 1e-10

/** Absolute-tolerance comparison (the old assertEquals(expected, actual, delta)). */
private fun near(expected: Double, actual: Double, delta: Double) {
    expect(abs(expected - actual) <= delta).toBeTrue()
}

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("wave/construction") {
        val w = Wave(1.0, 440.0)
        expect(w.amplitude).toBe(1.0); expect(w.frequency).toBe(440.0); expect(w.phase).toBe(0.0)
        Verdict.Pass
    }

    suite.add("wave/construction-with-phase") {
        near(PI / 2, Wave(2.0, 100.0, PI / 2).phase, EPS)
        Verdict.Pass
    }

    suite.add("wave/period") {
        near(0.25, Wave(1.0, 4.0).period, EPS)
        Verdict.Pass
    }

    suite.add("wave/angular-frequency") {
        near(2 * PI, Wave(1.0, 1.0).angularFrequency, EPS)
        Verdict.Pass
    }

    suite.add("wave/zero-crossing") {
        near(0.0, Wave(1.0, 1.0).evaluate(0.0), EPS)
        Verdict.Pass
    }

    suite.add("wave/peak") {
        near(3.0, Wave(3.0, 1.0).evaluate(0.25), 1e-9)
        Verdict.Pass
    }

    suite.add("wave/periodicity") {
        val w = Wave(2.0, 5.0)
        near(w.evaluate(0.123), w.evaluate(0.123 + w.period), 1e-9)
        Verdict.Pass
    }

    suite.add("wave/phase-shift") {
        near(1.0, Wave(1.0, 1.0, PI / 2).evaluate(0.0), 1e-9)
        Verdict.Pass
    }

    suite.add("wave/trough") {
        near(-2.0, Wave(2.0, 1.0).evaluate(0.75), 1e-9)
        Verdict.Pass
    }

    suite.add("wave/zero-amplitude") {
        near(0.0, Wave(0.0, 1.0).evaluate(0.5), EPS)
        expect(Wave(0.0, 1e300, PI / 2).evaluate(Double.MAX_VALUE)).toBe(0.0)
        Verdict.Pass
    }

    suite.add("wave/opposite-phase") {
        val w1 = Wave(1.0, 1.0, 0.0)
        val w2 = Wave(1.0, 1.0, PI)
        near(0.0, w1.evaluate(0.3) + w2.evaluate(0.3), 1e-9)
        Verdict.Pass
    }

    suite.add("wave/negative-amplitude-throws") {
        expectThrown { Wave(-1.0, 1.0) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("wave/zero-frequency-throws") {
        expectThrown { Wave(1.0, 0.0) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("wave/non-finite-and-overflowing-parameters-throw") {
        expectThrown { Wave(Double.NaN, 1.0) }.toThrow<IllegalArgumentException>()
        expectThrown { Wave(Double.POSITIVE_INFINITY, 1.0) }.toThrow<IllegalArgumentException>()
        expectThrown { Wave(1.0, Double.NaN) }.toThrow<IllegalArgumentException>()
        expectThrown { Wave(1.0, Double.POSITIVE_INFINITY) }.toThrow<IllegalArgumentException>()
        expectThrown { Wave(1.0, Double.MAX_VALUE) }.toThrow<IllegalArgumentException>()
        expectThrown { Wave(1.0, 1.0, Double.NaN) }.toThrow<IllegalArgumentException>()
        expectThrown { Wave(1.0, 1.0, Double.POSITIVE_INFINITY) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("wave/non-finite-time-throws") {
        val wave = Wave(1.0, 1.0)
        expectThrown { wave.evaluate(Double.NaN) }.toThrow<IllegalArgumentException>()
        expectThrown { wave.evaluate(Double.POSITIVE_INFINITY) }.toThrow<IllegalArgumentException>()
        Verdict.Pass
    }

    suite.add("wave/extreme-finite-evaluation-stays-amplitude-bounded") {
        val wave = Wave(Double.MAX_VALUE, 1e300, PI / 2)
        val value = wave.evaluate(Double.MAX_VALUE)
        expect(value.isFinite()).toBeTrue()
        expect(abs(value) <= wave.amplitude).toBeTrue()
        Verdict.Pass
    }

    suite.add("wave/high-frequency") {
        val w = Wave(1.0, 1000.0)
        near(0.001, w.period, EPS)
        near(1.0, w.evaluate(0.00025), 1e-8)
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
