package com.codingadventures.activationfunctions

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.math.abs
import kotlin.system.exitProcess

private const val EPS = 1e-10

private fun expectClose(actual: Double, expected: Double, eps: Double = EPS) {
    expect(abs(actual - expected)).toBeLessThanOrEqual(eps)
}

fun buildSuite(): Suite {
    val suite = Suite()

    // ========================================================================
    // Linear Tests
    // ========================================================================

    suite.add("linear/negative") {
        expectClose(ActivationFunctions.linear(-3.0), -3.0)
        Verdict.Pass
    }
    suite.add("linear/zero") {
        expectClose(ActivationFunctions.linear(0.0), 0.0)
        Verdict.Pass
    }
    suite.add("linear/positive") {
        expectClose(ActivationFunctions.linear(5.0), 5.0)
        Verdict.Pass
    }
    suite.add("linear/deriv-everywhere") {
        expectClose(ActivationFunctions.linearDerivative(-3.0), 1.0)
        expectClose(ActivationFunctions.linearDerivative(0.0), 1.0)
        expectClose(ActivationFunctions.linearDerivative(5.0), 1.0)
        Verdict.Pass
    }

    // ========================================================================
    // Sigmoid Tests
    // ========================================================================

    suite.add("sigmoid/at-zero") {
        expectClose(ActivationFunctions.sigmoid(0.0), 0.5)
        Verdict.Pass
    }
    suite.add("sigmoid/positive") {
        expectClose(ActivationFunctions.sigmoid(1.0), 0.7310585786300049)
        Verdict.Pass
    }
    suite.add("sigmoid/negative") {
        expectClose(ActivationFunctions.sigmoid(-1.0), 0.2689414213699951)
        Verdict.Pass
    }
    suite.add("sigmoid/large-positive") {
        expectClose(ActivationFunctions.sigmoid(10.0), 0.9999546021312976, 1e-8)
        Verdict.Pass
    }
    suite.add("sigmoid/overflow-negative") {
        expect(ActivationFunctions.sigmoid(-710.0)).toBe(0.0)
        Verdict.Pass
    }
    suite.add("sigmoid/overflow-positive") {
        expect(ActivationFunctions.sigmoid(710.0)).toBe(1.0)
        Verdict.Pass
    }
    suite.add("sigmoid/symmetry") {
        for (x in doubleArrayOf(0.5, 1.0, 2.0, 5.0, 10.0)) {
            expectClose(
                ActivationFunctions.sigmoid(-x),
                1.0 - ActivationFunctions.sigmoid(x),
            )
        }
        Verdict.Pass
    }
    suite.add("sigmoid/range") {
        for (x in doubleArrayOf(-100.0, -10.0, -1.0, 0.0, 1.0, 10.0, 100.0)) {
            val s = ActivationFunctions.sigmoid(x)
            expect(s >= 0.0 && s <= 1.0).toBeTrue()
        }
        Verdict.Pass
    }

    // ========================================================================
    // Sigmoid Derivative Tests
    // ========================================================================

    suite.add("sigmoid-deriv/at-zero") {
        expectClose(ActivationFunctions.sigmoidDerivative(0.0), 0.25)
        Verdict.Pass
    }
    suite.add("sigmoid-deriv/at-one") {
        expectClose(ActivationFunctions.sigmoidDerivative(1.0), 0.19661193324148185)
        Verdict.Pass
    }
    suite.add("sigmoid-deriv/saturated") {
        expectClose(ActivationFunctions.sigmoidDerivative(10.0), 0.0000453978, 1e-8)
        Verdict.Pass
    }
    suite.add("sigmoid-deriv/non-negative") {
        for (x in doubleArrayOf(-10.0, -1.0, 0.0, 1.0, 10.0)) {
            expect(ActivationFunctions.sigmoidDerivative(x)).toBeGreaterThanOrEqual(0.0)
        }
        Verdict.Pass
    }

    // ========================================================================
    // ReLU Tests
    // ========================================================================

    suite.add("relu/positive") {
        expect(ActivationFunctions.relu(5.0)).toBe(5.0)
        Verdict.Pass
    }
    suite.add("relu/negative") {
        expect(ActivationFunctions.relu(-3.0)).toBe(0.0)
        Verdict.Pass
    }
    suite.add("relu/zero") {
        expect(ActivationFunctions.relu(0.0)).toBe(0.0)
        Verdict.Pass
    }
    suite.add("relu/idempotence") {
        for (x in doubleArrayOf(-5.0, -1.0, 0.0, 1.0, 5.0)) {
            val r = ActivationFunctions.relu(x)
            expectClose(ActivationFunctions.relu(r), r)
        }
        Verdict.Pass
    }

    // ========================================================================
    // ReLU Derivative Tests
    // ========================================================================

    suite.add("relu-deriv/positive") {
        expect(ActivationFunctions.reluDerivative(5.0)).toBe(1.0)
        Verdict.Pass
    }
    suite.add("relu-deriv/negative") {
        expect(ActivationFunctions.reluDerivative(-3.0)).toBe(0.0)
        Verdict.Pass
    }
    suite.add("relu-deriv/zero") {
        expect(ActivationFunctions.reluDerivative(0.0)).toBe(0.0)
        Verdict.Pass
    }

    // ========================================================================
    // Leaky ReLU Tests
    // ========================================================================

    suite.add("leaky-relu/positive") {
        expectClose(ActivationFunctions.leakyRelu(5.0), 5.0)
        Verdict.Pass
    }
    suite.add("leaky-relu/negative") {
        expectClose(ActivationFunctions.leakyRelu(-3.0), -0.03)
        Verdict.Pass
    }
    suite.add("leaky-relu/zero") {
        expectClose(ActivationFunctions.leakyRelu(0.0), 0.0)
        Verdict.Pass
    }
    suite.add("leaky-relu/deriv-positive") {
        expectClose(ActivationFunctions.leakyReluDerivative(5.0), 1.0)
        Verdict.Pass
    }
    suite.add("leaky-relu/deriv-negative") {
        expectClose(ActivationFunctions.leakyReluDerivative(-3.0), 0.01)
        Verdict.Pass
    }
    suite.add("leaky-relu/deriv-zero") {
        expectClose(ActivationFunctions.leakyReluDerivative(0.0), 0.01)
        Verdict.Pass
    }

    // ========================================================================
    // Tanh Tests
    // ========================================================================

    suite.add("tanh/at-zero") {
        expectClose(ActivationFunctions.tanh(0.0), 0.0)
        Verdict.Pass
    }
    suite.add("tanh/positive") {
        expectClose(ActivationFunctions.tanh(1.0), 0.7615941559557649)
        Verdict.Pass
    }
    suite.add("tanh/negative") {
        expectClose(ActivationFunctions.tanh(-1.0), -0.7615941559557649)
        Verdict.Pass
    }
    suite.add("tanh/odd-symmetry") {
        for (x in doubleArrayOf(0.5, 1.0, 2.0, 5.0)) {
            expectClose(
                ActivationFunctions.tanh(-x),
                -ActivationFunctions.tanh(x),
            )
        }
        Verdict.Pass
    }
    suite.add("tanh/range") {
        for (x in doubleArrayOf(-100.0, -10.0, -1.0, 0.0, 1.0, 10.0, 100.0)) {
            val t = ActivationFunctions.tanh(x)
            expect(t >= -1.0 && t <= 1.0).toBeTrue()
        }
        Verdict.Pass
    }

    // ========================================================================
    // Tanh Derivative Tests
    // ========================================================================

    suite.add("tanh-deriv/at-zero") {
        expectClose(ActivationFunctions.tanhDerivative(0.0), 1.0)
        Verdict.Pass
    }
    suite.add("tanh-deriv/at-one") {
        expectClose(ActivationFunctions.tanhDerivative(1.0), 0.4199743416140261)
        Verdict.Pass
    }
    suite.add("tanh-deriv/non-negative") {
        for (x in doubleArrayOf(-10.0, -1.0, 0.0, 1.0, 10.0)) {
            expect(ActivationFunctions.tanhDerivative(x)).toBeGreaterThanOrEqual(0.0)
        }
        Verdict.Pass
    }

    // ========================================================================
    // Softplus Tests
    // ========================================================================

    suite.add("softplus/at-zero") {
        expectClose(ActivationFunctions.softplus(0.0), 0.6931471805599453)
        Verdict.Pass
    }
    suite.add("softplus/positive") {
        expectClose(ActivationFunctions.softplus(1.0), 1.3132616875182228)
        Verdict.Pass
    }
    suite.add("softplus/negative") {
        expectClose(ActivationFunctions.softplus(-1.0), 0.31326168751822286)
        Verdict.Pass
    }
    suite.add("softplus/large-positive-stable") {
        expect(ActivationFunctions.softplus(1000.0)).toBeGreaterThan(999.0)
        Verdict.Pass
    }
    suite.add("softplus/derivative-equals-sigmoid") {
        expectClose(ActivationFunctions.softplusDerivative(0.0), 0.5)
        expectClose(ActivationFunctions.softplusDerivative(1.0), ActivationFunctions.sigmoid(1.0))
        expectClose(ActivationFunctions.softplusDerivative(-1.0), ActivationFunctions.sigmoid(-1.0))
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
