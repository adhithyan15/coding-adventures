package com.codingadventures.gradientdescent

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import java.util.SplittableRandom
import kotlin.math.abs
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    val t = GradientDescentTest()

    add(suite, "specParityVector", t::specParityVector)
    add(suite, "dyadicWitnessIsExact", t::dyadicWitnessIsExact)
    add(suite, "singleElementAndZeroLearningRate", t::singleElementAndZeroLearningRate)
    add(suite, "negativeLearningRateIsGradientAscent", t::negativeLearningRateIsGradientAscent)
    add(suite, "returnsFreshArrayAndDoesNotMutateInputs", t::returnsFreshArrayAndDoesNotMutateInputs)
    add(suite, "subnormalAndSignedZeroInputsAreFinite", t::subnormalAndSignedZeroInputsAreFinite)
    add(suite, "errorCodesCarryContractIdsAndMessages", t::errorCodesCarryContractIdsAndMessages)

    add(suite, "class1PrecedenceNullOverLengthMismatch", t::class1PrecedenceNullOverLengthMismatch)
    add(suite, "class1PrecedenceLengthMismatchOverEmpty", t::class1PrecedenceLengthMismatchOverEmpty)
    add(suite, "class1PrecedenceEmptyOverInputTooLarge", t::class1PrecedenceEmptyOverInputTooLarge)
    add(suite, "class1PrecedenceInputTooLargeOverNonFiniteLearningRate", t::class1PrecedenceInputTooLargeOverNonFiniteLearningRate)
    add(suite, "class1PrecedenceNonFiniteLearningRateOverNonFiniteInput", t::class1PrecedenceNonFiniteLearningRateOverNonFiniteInput)
    add(suite, "class1PrecedenceNonFiniteInputOverNumericOverflow", t::class1PrecedenceNonFiniteInputOverNumericOverflow)
    add(suite, "class2VectorDosCeilingAtBoundary", t::class2VectorDosCeilingAtBoundary)
    add(suite, "class3NonFiniteWeightsAndGradientsRejected", t::class3NonFiniteWeightsAndGradientsRejected)
    add(suite, "class3NumericOverflowRefused", t::class3NumericOverflowRefused)
    add(suite, "class4AliasSafetyAndCallerMutationIsolation", t::class4AliasSafetyAndCallerMutationIsolation)
    add(suite, "class5PayloadBlindConfidentiality", t::class5PayloadBlindConfidentiality)
    add(suite, "prngDyadicMultiStepLinearity", t::prngDyadicMultiStepLinearity)
    add(suite, "adversarialMutationFuzzLoop", t::adversarialMutationFuzzLoop)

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

class GradientDescentTest {

    companion object {
        private const val TOLERANCE = 1e-12

        private inline fun <reified E : Throwable> expectThrows(action: () -> Unit): E {
            try {
                action()
            } catch (caught: Throwable) {
                if (caught is E) {
                    return caught
                }
                throw BootstrapAssertionError("expected ${E::class.java.name}, got ${caught::class.java.name}")
            }
            throw BootstrapAssertionError("expected ${E::class.java.name}, but action returned normally")
        }

        private fun expectClose(expected: Double, actual: Double, tolerance: Double) {
            expect(actual.isFinite()).toBeTrue()
            expect(abs(actual - expected)).toBeLessThanOrEqual(tolerance)
        }

        private fun expectArrayClose(expected: DoubleArray, actual: DoubleArray, tolerance: Double) {
            expect(actual.size).toBe(expected.size)
            for (i in expected.indices) {
                expectClose(expected[i], actual[i], tolerance)
            }
        }

        private fun expectError(
            expected: GradientDescentErrorCode,
            weights: DoubleArray?,
            gradients: DoubleArray?,
            lr: Double
        ): InvalidGradientDescentInputException {
            val e = expectThrows<InvalidGradientDescentInputException> {
                GradientDescent.sgd(weights, gradients, lr)
            }
            expect(e.code).toBeSameAs(expected)
            expect(e.errorId).toBe(expected.errorId)
            expect(e.message).toBe(expected.message)
            return e
        }

        private fun filled(length: Int, value: Double): DoubleArray {
            val values = DoubleArray(length)
            values.fill(value)
            return values
        }
    }

    fun specParityVector() {
        val w = doubleArrayOf(1.0, -0.5, 2.0)
        val g = doubleArrayOf(0.1, -0.2, 0.0)
        val lr = 0.1
        val result = GradientDescent.sgd(w, g, lr)
        expectArrayClose(doubleArrayOf(0.99, -0.48, 2.0), result, TOLERANCE)
        for (i in w.indices) {
            val step = lr * g[i]
            val reference = w[i] - step
            expect(java.lang.Double.doubleToRawLongBits(result[i])).toBe(
                java.lang.Double.doubleToRawLongBits(reference)
            )
        }
    }

    fun dyadicWitnessIsExact() {
        val result = GradientDescent.sgd(
            doubleArrayOf(1.0, -0.5, 2.0),
            doubleArrayOf(0.5, -0.25, 0.0),
            0.5
        )
        expectArrayClose(doubleArrayOf(0.75, -0.375, 2.0), result, 0.0)
    }

    fun singleElementAndZeroLearningRate() {
        expectArrayClose(
            doubleArrayOf(3.0),
            GradientDescent.sgd(doubleArrayOf(3.0), doubleArrayOf(100.0), 0.0),
            0.0
        )
    }

    fun negativeLearningRateIsGradientAscent() {
        expectArrayClose(
            doubleArrayOf(2.0),
            GradientDescent.sgd(doubleArrayOf(1.0), doubleArrayOf(1.0), -1.0),
            0.0
        )
    }

    fun returnsFreshArrayAndDoesNotMutateInputs() {
        val w = doubleArrayOf(1.0, 2.0)
        val g = doubleArrayOf(0.5, 0.5)
        val result = GradientDescent.sgd(w, g, 1.0)
        expect(result).not().toBeSameAs(w)
        expect(result).not().toBeSameAs(g)
        expectArrayClose(doubleArrayOf(1.0, 2.0), w, 0.0)
        expectArrayClose(doubleArrayOf(0.5, 0.5), g, 0.0)
        expectArrayClose(doubleArrayOf(0.5, 1.5), result, 0.0)
    }

    fun subnormalAndSignedZeroInputsAreFinite() {
        val result = GradientDescent.sgd(
            doubleArrayOf(Double.MIN_VALUE, -0.0),
            doubleArrayOf(-0.0, Double.MIN_VALUE),
            1.0
        )
        expectClose(Double.MIN_VALUE, result[0], 0.0)
        expectClose(-Double.MIN_VALUE, result[1], 0.0)
    }

    fun errorCodesCarryContractIdsAndMessages() {
        val ids = mutableSetOf<String>()
        for (code in GradientDescentErrorCode.values()) {
            expect(ids.add(code.errorId)).toBeTrue()
            expect(code.message.isNotEmpty()).toBeTrue()
            val ex = InvalidGradientDescentInputException(code)
            expect(ex.errorId).toBe(code.errorId)
            expect(ex.message).toBe(code.message)
            expect(ex.code).toBeSameAs(code)
        }
        expect(ids.size).toBe(7)
        expect(GradientDescentConstants.VERSION).toBe("0.1.0")
        expect(GradientDescentConstants.MAX_VECTOR_LENGTH).toBe(1_048_576)
        expect(GradientDescentMessages.REDACTED_PLACEHOLDER).toBe("<redacted>")
        expect(GradientDescentMessages.INVALID_PLACEHOLDER).toBe("<invalid>")
    }

    // ----------------- 5-Class ML02 Optimizer Security Showcase -----------------

    fun class1PrecedenceNullOverLengthMismatch() {
        expectError(GradientDescentErrorCode.NULL_INPUT, null, doubleArrayOf(1.0), 0.1)
        expectError(GradientDescentErrorCode.NULL_INPUT, doubleArrayOf(1.0), null, 0.1)
        expectError(GradientDescentErrorCode.NULL_INPUT, null, null, 0.1)
    }

    fun class1PrecedenceLengthMismatchOverEmpty() {
        expectError(GradientDescentErrorCode.LENGTH_MISMATCH, doubleArrayOf(), doubleArrayOf(1.0), 0.1)
        expectError(GradientDescentErrorCode.LENGTH_MISMATCH, doubleArrayOf(1.0), doubleArrayOf(), 0.1)
    }

    fun class1PrecedenceEmptyOverInputTooLarge() {
        expectError(GradientDescentErrorCode.EMPTY_INPUT, doubleArrayOf(), doubleArrayOf(), 0.1)
    }

    fun class1PrecedenceInputTooLargeOverNonFiniteLearningRate() {
        val tooLarge = filled(GradientDescentConstants.MAX_VECTOR_LENGTH + 1, 1.0)
        expectError(GradientDescentErrorCode.INPUT_TOO_LARGE, tooLarge, tooLarge, Double.NaN)
    }

    fun class1PrecedenceNonFiniteLearningRateOverNonFiniteInput() {
        expectError(
            GradientDescentErrorCode.NON_FINITE_LEARNING_RATE,
            doubleArrayOf(Double.NaN),
            doubleArrayOf(1.0),
            Double.NaN
        )
        expectError(
            GradientDescentErrorCode.NON_FINITE_LEARNING_RATE,
            doubleArrayOf(1.0),
            doubleArrayOf(Double.POSITIVE_INFINITY),
            Double.POSITIVE_INFINITY
        )
    }

    fun class1PrecedenceNonFiniteInputOverNumericOverflow() {
        expectError(
            GradientDescentErrorCode.NON_FINITE_INPUT,
            doubleArrayOf(1e308, Double.NaN),
            doubleArrayOf(-1e308, 0.0),
            1.0
        )
    }

    fun class2VectorDosCeilingAtBoundary() {
        val atLimit = filled(GradientDescentConstants.MAX_VECTOR_LENGTH, 1.0)
        val result = GradientDescent.sgd(atLimit, atLimit, 0.5)
        expect(result.size).toBe(GradientDescentConstants.MAX_VECTOR_LENGTH)
        expectClose(0.5, result[0], 0.0)

        val overLimit = filled(GradientDescentConstants.MAX_VECTOR_LENGTH + 1, 1.0)
        expectError(GradientDescentErrorCode.INPUT_TOO_LARGE, overLimit, overLimit, 0.5)
    }

    fun class3NonFiniteWeightsAndGradientsRejected() {
        val badValues = doubleArrayOf(Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY)
        for (bad in badValues) {
            expectError(GradientDescentErrorCode.NON_FINITE_INPUT, doubleArrayOf(bad), doubleArrayOf(1.0), 0.1)
            expectError(GradientDescentErrorCode.NON_FINITE_INPUT, doubleArrayOf(1.0), doubleArrayOf(bad), 0.1)
            expectError(GradientDescentErrorCode.NON_FINITE_LEARNING_RATE, doubleArrayOf(1.0), doubleArrayOf(1.0), bad)
        }
    }

    fun class3NumericOverflowRefused() {
        // Step addition causes overflow
        expectError(
            GradientDescentErrorCode.NUMERIC_OVERFLOW,
            doubleArrayOf(1e308),
            doubleArrayOf(-1e308),
            1.0
        )
        // Multiplication causes step overflow
        expectError(
            GradientDescentErrorCode.NUMERIC_OVERFLOW,
            doubleArrayOf(0.0),
            doubleArrayOf(1e200),
            1e200
        )
    }

    fun class4AliasSafetyAndCallerMutationIsolation() {
        val x = doubleArrayOf(1.0, -2.0, 4.0)
        val result = GradientDescent.sgd(x, x, 0.5)
        expectArrayClose(doubleArrayOf(0.5, -1.0, 2.0), result, 0.0)
        expectArrayClose(doubleArrayOf(1.0, -2.0, 4.0), x, 0.0)
        x[0] = 999.0
        expectClose(0.5, result[0], 0.0)
    }

    fun class5PayloadBlindConfidentiality() {
        val sentinelWeight = 13371337.0
        val sentinelRate = 0.4242
        val weights = filled(7, sentinelWeight)
        val gradients = filled(7, Double.NaN)

        val forbidden = listOf(
            sentinelWeight.toString(),
            "13371337",
            sentinelRate.toString(),
            "0.4242",
            "7"
        )

        val runs = listOf(
            { GradientDescent.sgd(weights, gradients, sentinelRate) },
            { GradientDescent.sgd(weights, doubleArrayOf(1.0), sentinelRate) },
            { GradientDescent.sgd(doubleArrayOf(sentinelWeight), doubleArrayOf(1.0), Double.NaN) }
        )

        for (run in runs) {
            val ex = expectThrows<InvalidGradientDescentInputException> { run() }
            val message = ex.message ?: ""
            val asString = ex.toString()
            for (secret in forbidden) {
                expect(message.contains(secret)).toBeFalse()
                expect(asString.contains(secret)).toBeFalse()
            }
        }
    }

    fun prngDyadicMultiStepLinearity() {
        val rng = SplittableRandom(0xC0FFEE)
        fun dyadic(maxK: Int, shift: Int): Double {
            return (rng.nextInt(2 * maxK + 1) - maxK).toDouble() / (1 shl shift)
        }

        for (iteration in 0 until 500) {
            val length = 1 + rng.nextInt(16)
            val weights = DoubleArray(length) { dyadic(64, 4) }
            val gradients = DoubleArray(length) { dyadic(64, 4) }
            val a = dyadic(8, 3)
            val b = dyadic(8, 3)
            val twoSteps = GradientDescent.sgd(GradientDescent.sgd(weights, gradients, a), gradients, b)
            val oneStep = GradientDescent.sgd(weights, gradients, a + b)
            expectArrayClose(twoSteps, oneStep, 0.0)
        }
    }

    fun adversarialMutationFuzzLoop() {
        val rng = SplittableRandom(0x5EED1234)
        val specials = doubleArrayOf(
            Double.NaN,
            Double.POSITIVE_INFINITY,
            Double.NEGATIVE_INFINITY,
            0.0,
            -0.0,
            1e308,
            -1e308,
            Double.MIN_VALUE,
            Double.MAX_VALUE
        )

        fun pick(): Double {
            return if (rng.nextInt(4) == 0) {
                specials[rng.nextInt(specials.size)]
            } else {
                (rng.nextDouble() - 0.5) * 1e6
            }
        }

        val knownCodes = GradientDescentErrorCode.values().toSet()
        var accepted = 0
        var rejected = 0

        for (i in 0 until 10_000) {
            val wLen = rng.nextInt(9)
            val gLen = if (rng.nextInt(10) == 0) rng.nextInt(9) else wLen
            val weights = DoubleArray(wLen) { pick() }
            val gradients = DoubleArray(gLen) { pick() }
            val lr = pick()
            try {
                val result = GradientDescent.sgd(weights, gradients, lr)
                expect(result.size).toBe(wLen)
                for (v in result) {
                    expect(v.isFinite()).toBeTrue()
                }
                accepted++
            } catch (e: InvalidGradientDescentInputException) {
                expect(knownCodes.contains(e.code)).toBeTrue()
                rejected++
            }
        }

        expect(accepted > 0).toBeTrue()
        expect(rejected > 0).toBeTrue()
    }
}
