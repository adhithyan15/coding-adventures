package com.codingadventures.twolayernetwork

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerTwoLayerNetworkTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

private data class ExampleCase(
    val name: String,
    val inputs: Array<DoubleArray>,
    val targets: Array<DoubleArray>,
    val hiddenCount: Int,
)

private val inputs = arrayOf(
    doubleArrayOf(0.0, 0.0),
    doubleArrayOf(0.0, 1.0),
    doubleArrayOf(1.0, 0.0),
    doubleArrayOf(1.0, 1.0),
)
private val targets = arrayOf(doubleArrayOf(0.0), doubleArrayOf(1.0), doubleArrayOf(1.0), doubleArrayOf(0.0))

private fun sampleParameters(inputCount: Int, hiddenCount: Int): Parameters =
    Parameters(
        inputToHiddenWeights = Array(inputCount) { feature ->
            DoubleArray(hiddenCount) { hidden -> 0.17 * (feature + 1) - 0.11 * (hidden + 1) }
        },
        hiddenBiases = DoubleArray(hiddenCount) { hidden -> 0.05 * (hidden - 1) },
        hiddenToOutputWeights = Array(hiddenCount) { hidden -> doubleArrayOf(0.13 * (hidden + 1) - 0.25) },
        outputBiases = doubleArrayOf(0.02),
    )

internal fun registerTwoLayerNetworkTests(suite: Suite) {
    suite.add("two_layer_network/forward_pass_exposes_hidden_activations") {
        val pass = forward(inputs, xorWarmStartParameters())

        expect(pass.hiddenActivations.size).toBe(4)
        expect(pass.hiddenActivations[0].size).toBe(2)
        expect(pass.predictions[1][0]).toBeGreaterThan(0.7)
        expect(pass.predictions[0][0]).toBeLessThan(0.3)
        Verdict.PASS
    }

    suite.add("two_layer_network/training_step_exposes_both_layer_gradients") {
        val step = trainOneEpoch(inputs, targets, xorWarmStartParameters(), 0.5)

        expect(step.inputToHiddenWeightGradients.size).toBe(2)
        expect(step.inputToHiddenWeightGradients[0].size).toBe(2)
        expect(step.hiddenToOutputWeightGradients.size).toBe(2)
        expect(step.hiddenToOutputWeightGradients[0].size).toBe(1)
        Verdict.PASS
    }

    suite.add("two_layer_network/hidden_layer_teaching_examples_run_one_training_step") {
        val cases = listOf(
            ExampleCase(
                "XNOR",
                inputs,
                arrayOf(doubleArrayOf(1.0), doubleArrayOf(0.0), doubleArrayOf(0.0), doubleArrayOf(1.0)),
                3,
            ),
            ExampleCase(
                "absolute value",
                arrayOf(doubleArrayOf(-1.0), doubleArrayOf(-0.5), doubleArrayOf(0.0), doubleArrayOf(0.5), doubleArrayOf(1.0)),
                arrayOf(doubleArrayOf(1.0), doubleArrayOf(0.5), doubleArrayOf(0.0), doubleArrayOf(0.5), doubleArrayOf(1.0)),
                4,
            ),
            ExampleCase(
                "piecewise pricing",
                arrayOf(doubleArrayOf(0.1), doubleArrayOf(0.3), doubleArrayOf(0.5), doubleArrayOf(0.7), doubleArrayOf(0.9)),
                arrayOf(doubleArrayOf(0.12), doubleArrayOf(0.25), doubleArrayOf(0.55), doubleArrayOf(0.88), doubleArrayOf(0.88)),
                4,
            ),
            ExampleCase(
                "circle classifier",
                arrayOf(doubleArrayOf(0.0, 0.0), doubleArrayOf(0.5, 0.0), doubleArrayOf(1.0, 1.0), doubleArrayOf(-0.5, 0.5), doubleArrayOf(-1.0, 0.0)),
                arrayOf(doubleArrayOf(1.0), doubleArrayOf(1.0), doubleArrayOf(0.0), doubleArrayOf(1.0), doubleArrayOf(0.0)),
                5,
            ),
            ExampleCase(
                "two moons",
                arrayOf(doubleArrayOf(1.0, 0.0), doubleArrayOf(0.0, 0.5), doubleArrayOf(0.5, 0.85), doubleArrayOf(0.5, -0.35), doubleArrayOf(-1.0, 0.0), doubleArrayOf(2.0, 0.5)),
                arrayOf(doubleArrayOf(0.0), doubleArrayOf(1.0), doubleArrayOf(0.0), doubleArrayOf(1.0), doubleArrayOf(0.0), doubleArrayOf(1.0)),
                5,
            ),
            ExampleCase(
                "interaction features",
                arrayOf(doubleArrayOf(0.2, 0.25, 0.0), doubleArrayOf(0.6, 0.5, 1.0), doubleArrayOf(1.0, 0.75, 1.0), doubleArrayOf(1.0, 1.0, 0.0)),
                arrayOf(doubleArrayOf(0.08), doubleArrayOf(0.72), doubleArrayOf(0.96), doubleArrayOf(0.76)),
                5,
            ),
        )

        for (example in cases) {
            val step = trainOneEpoch(
                example.inputs,
                example.targets,
                sampleParameters(example.inputs[0].size, example.hiddenCount),
                0.4,
            )

            if (step.loss < 0.0) {
                throw BootstrapAssertionError("${example.name}: expected non-negative loss, got ${step.loss}")
            }
            if (step.inputToHiddenWeightGradients.size != example.inputs[0].size) {
                throw BootstrapAssertionError("${example.name}: inputToHiddenWeightGradients size mismatch")
            }
            if (step.hiddenToOutputWeightGradients.size != example.hiddenCount) {
                throw BootstrapAssertionError("${example.name}: hiddenToOutputWeightGradients size mismatch")
            }
        }
        Verdict.PASS
    }
}
