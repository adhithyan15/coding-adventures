package com.codingadventures.lossfunctions

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import com.codingadventures.testbootstrapkt.l0.expectThrown
import kotlin.math.abs
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = LossFunctionsTest()

    add(suite, "mse/parityVector", t::mseParityVector)
    add(suite, "mse/perfectPrediction", t::msePerfectPrediction)
    add(suite, "mse/symmetry", t::mseSymmetry)
    add(suite, "mse/derivative", t::mseDerivative)
    add(suite, "mse/derivativeSignConvention", t::mseDerivativeSignConvention)

    add(suite, "mae/parityVector", t::maeParityVector)
    add(suite, "mae/perfectPrediction", t::maePerfectPrediction)
    add(suite, "mae/derivative", t::maeDerivative)
    add(suite, "mae/derivativeAtZero", t::maeDerivativeAtZero)

    add(suite, "bce/parityVector", t::bceParityVector)
    add(suite, "bce/nonNegative", t::bceNonNegative)
    add(suite, "bce/derivativeFinite", t::bceDerivativeFinite)
    add(suite, "bce/handlesEdgePredictions", t::bceHandlesEdgePredictions)

    add(suite, "cce/parityVector", t::cceParityVector)
    add(suite, "cce/onlyCorrectClassContributes", t::cceOnlyCorrectClassContributes)
    add(suite, "cce/nonNegative", t::cceNonNegative)
    add(suite, "cce/derivative", t::cceDerivative)
    add(suite, "cce/handlesZeroPredictions", t::cceHandlesZeroPredictions)

    add(suite, "validation/emptyArrayThrows", t::emptyArrayThrows)
    add(suite, "validation/mismatchedLengthThrows", t::mismatchedLengthThrows)

    add(suite, "singleElement/mse", t::singleElementMse)
    add(suite, "singleElement/mae", t::singleElementMae)

    exitProcess(L0Runner.runMain(suite, args))
}

private fun add(suite: Suite, id: String, body: () -> Unit) {
    suite.add(id) {
        try {
            body()
            Verdict.Pass
        } catch (e: BootstrapAssertionError) {
            Verdict.Fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

class LossFunctionsTest {

    private val tol = 1e-7

    private fun assertClose(expected: Double, actual: Double, epsilon: Double) {
        expect(actual.isFinite()).toBeTrue()
        expect(abs(actual - expected)).toBeLessThanOrEqual(epsilon)
    }

    // ========================================================================
    // MSE Tests
    // ========================================================================

    fun mseParityVector() {
        val result = LossFunctions.mse(
            doubleArrayOf(1.0, 0.0, 0.0),
            doubleArrayOf(0.9, 0.1, 0.2))
        assertClose(0.02, result, tol)
    }

    fun msePerfectPrediction() {
        val result = LossFunctions.mse(
            doubleArrayOf(1.0, 2.0, 3.0),
            doubleArrayOf(1.0, 2.0, 3.0))
        assertClose(0.0, result, tol)
    }

    fun mseSymmetry() {
        val a = doubleArrayOf(1.0, 2.0, 3.0)
        val b = doubleArrayOf(1.5, 2.5, 3.5)
        assertClose(LossFunctions.mse(a, b), LossFunctions.mse(b, a), tol)
    }

    fun mseDerivative() {
        val grad = LossFunctions.mseDerivative(
            doubleArrayOf(1.0, 0.0, 0.0),
            doubleArrayOf(0.9, 0.1, 0.2))
        val expected = doubleArrayOf(-2.0 / 30.0, 2.0 / 30.0, 4.0 / 30.0)
        for (i in grad.indices) {
            assertClose(expected[i], grad[i], tol)
        }
    }

    fun mseDerivativeSignConvention() {
        val grad = LossFunctions.mseDerivative(doubleArrayOf(0.0), doubleArrayOf(1.0))
        expect(grad[0] > 0.0).toBeTrue()
    }

    // ========================================================================
    // MAE Tests
    // ========================================================================

    fun maeParityVector() {
        val result = LossFunctions.mae(
            doubleArrayOf(1.0, 0.0, 0.0),
            doubleArrayOf(0.9, 0.1, 0.2))
        assertClose(0.1333333333, result, tol)
    }

    fun maePerfectPrediction() {
        val result = LossFunctions.mae(
            doubleArrayOf(1.0, 2.0, 3.0),
            doubleArrayOf(1.0, 2.0, 3.0))
        assertClose(0.0, result, tol)
    }

    fun maeDerivative() {
        val grad = LossFunctions.maeDerivative(
            doubleArrayOf(1.0, 0.0, 0.0),
            doubleArrayOf(0.9, 0.1, 0.2))
        val expected = doubleArrayOf(-1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0)
        for (i in grad.indices) {
            assertClose(expected[i], grad[i], tol)
        }
    }

    fun maeDerivativeAtZero() {
        val grad = LossFunctions.maeDerivative(doubleArrayOf(1.0), doubleArrayOf(1.0))
        assertClose(0.0, grad[0], tol)
    }

    // ========================================================================
    // BCE Tests
    // ========================================================================

    fun bceParityVector() {
        val result = LossFunctions.bce(
            doubleArrayOf(1.0, 0.0, 1.0),
            doubleArrayOf(0.9, 0.1, 0.8))
        assertClose(0.1446215275, result, 1e-6)
    }

    fun bceNonNegative() {
        val result = LossFunctions.bce(
            doubleArrayOf(1.0, 0.0, 1.0),
            doubleArrayOf(0.5, 0.5, 0.5))
        expect(result >= 0.0).toBeTrue()
    }

    fun bceDerivativeFinite() {
        val grad = LossFunctions.bceDerivative(
            doubleArrayOf(1.0, 0.0),
            doubleArrayOf(0.9, 0.1))
        for (g in grad) {
            expect(g.isNaN()).toBeFalse()
            expect(g.isInfinite()).toBeFalse()
        }
    }

    fun bceHandlesEdgePredictions() {
        val result = LossFunctions.bce(doubleArrayOf(1.0, 0.0), doubleArrayOf(0.0, 1.0))
        expect(result.isNaN()).toBeFalse()
        expect(result.isInfinite()).toBeFalse()
    }

    // ========================================================================
    // CCE Tests
    // ========================================================================

    fun cceParityVector() {
        val result = LossFunctions.cce(
            doubleArrayOf(1.0, 0.0, 0.0),
            doubleArrayOf(0.8, 0.1, 0.1))
        assertClose(0.07438118, result, 1e-5)
    }

    fun cceOnlyCorrectClassContributes() {
        val loss1 = LossFunctions.cce(
            doubleArrayOf(1.0, 0.0, 0.0), doubleArrayOf(0.8, 0.1, 0.1))
        val loss2 = LossFunctions.cce(
            doubleArrayOf(1.0, 0.0, 0.0), doubleArrayOf(0.8, 0.05, 0.15))
        assertClose(loss1, loss2, tol)
    }

    fun cceNonNegative() {
        val result = LossFunctions.cce(
            doubleArrayOf(0.0, 1.0, 0.0),
            doubleArrayOf(0.1, 0.7, 0.2))
        expect(result >= 0.0).toBeTrue()
    }

    fun cceDerivative() {
        val grad = LossFunctions.cceDerivative(
            doubleArrayOf(1.0, 0.0, 0.0),
            doubleArrayOf(0.8, 0.1, 0.1))
        expect(grad[0] < 0.0).toBeTrue()
        assertClose(0.0, grad[1], 1e-5)
        assertClose(0.0, grad[2], 1e-5)
    }

    fun cceHandlesZeroPredictions() {
        val result = LossFunctions.cce(doubleArrayOf(1.0, 0.0), doubleArrayOf(0.0, 1.0))
        expect(result.isNaN()).toBeFalse()
        expect(result.isInfinite()).toBeFalse()
    }

    // ========================================================================
    // Validation Tests
    // ========================================================================

    fun emptyArrayThrows() {
        expectThrown {
            LossFunctions.mse(doubleArrayOf(), doubleArrayOf())
        }.toThrow<IllegalArgumentException>()
    }

    fun mismatchedLengthThrows() {
        expectThrown {
            LossFunctions.mse(doubleArrayOf(1.0), doubleArrayOf(1.0, 2.0))
        }.toThrow<IllegalArgumentException>()
    }

    // ========================================================================
    // Single Element Tests
    // ========================================================================

    fun singleElementMse() {
        assertClose(0.25, LossFunctions.mse(doubleArrayOf(1.0), doubleArrayOf(0.5)), tol)
    }

    fun singleElementMae() {
        assertClose(0.5, LossFunctions.mae(doubleArrayOf(1.0), doubleArrayOf(0.5)), tol)
    }
}
