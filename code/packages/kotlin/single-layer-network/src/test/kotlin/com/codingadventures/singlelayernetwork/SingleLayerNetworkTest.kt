package com.codingadventures.singlelayernetwork

import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

fun main(args: Array<String>) {
    val suite = Suite()
    registerSingleLayerNetworkTests(suite)
    exitProcess(L0Runner.runMain(suite, args))
}

internal fun registerSingleLayerNetworkTests(suite: Suite) {
    suite.add("single_layer_network/one_epoch_exposes_matrix_gradients") {
        val step = trainOneEpochWithMatrices(
            inputs = arrayOf(doubleArrayOf(1.0, 2.0)),
            targets = arrayOf(doubleArrayOf(3.0, 5.0)),
            weights = arrayOf(doubleArrayOf(0.0, 0.0), doubleArrayOf(0.0, 0.0)),
            biases = doubleArrayOf(0.0, 0.0),
            learningRate = 0.1,
        )

        expect(step.weightGradients[0][0]).toBeCloseTo(-3.0, 6)
        expect(step.weightGradients[1][1]).toBeCloseTo(-10.0, 6)
        expect(step.nextWeights[0][0]).toBeCloseTo(0.3, 6)
        expect(step.nextWeights[1][1]).toBeCloseTo(1.0, 6)
        Verdict.PASS
    }

    suite.add("single_layer_network/fit_learns_m_inputs_to_n_outputs") {
        val model = SingleLayerNetwork(3, 2)
        val history = model.fit(
            inputs = arrayOf(
                doubleArrayOf(0.0, 0.0, 1.0),
                doubleArrayOf(1.0, 2.0, 1.0),
                doubleArrayOf(2.0, 1.0, 1.0),
            ),
            targets = arrayOf(
                doubleArrayOf(1.0, -1.0),
                doubleArrayOf(3.0, 2.0),
                doubleArrayOf(4.0, 1.0),
            ),
            learningRate = 0.05,
            epochs = 500,
        )
        expect(history.last().loss).toBeLessThan(history.first().loss)
        expect(model.predict(arrayOf(doubleArrayOf(1.0, 1.0, 1.0)))[0].size).toBe(2)
        Verdict.PASS
    }
}
