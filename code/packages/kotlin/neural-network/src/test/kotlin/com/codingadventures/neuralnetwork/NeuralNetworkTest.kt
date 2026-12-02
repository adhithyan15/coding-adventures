package com.codingadventures.neuralnetwork

import com.codingadventures.testbootstrapkt.l0.BootstrapAssertionError
import com.codingadventures.testbootstrapkt.l0.FailureIds
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

internal fun Suite.registerTest(id: String, body: () -> Unit) {
    add(id) { _ ->
        try {
            body()
            Verdict.PASS
        } catch (e: BootstrapAssertionError) {
            Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.message)
        }
    }
}

object NeuralNetworkTest {

    @JvmStatic
    fun main(args: Array<String>) {
        val suite = Suite()
        register(suite)
        exitProcess(L0Runner.runMain(suite, args))
    }

    fun register(suite: Suite) {
        suite.registerTest("NeuralNetworkTest/buildsTinyWeightedGraph", ::buildsTinyWeightedGraph)
        suite.registerTest("NeuralNetworkTest/xorNetworkHasHiddenOutputEdge", ::xorNetworkHasHiddenOutputEdge)
    }

    private fun buildsTinyWeightedGraph() {
        val graph = createNeuralGraph("tiny")
        addInput(graph, "x0")
        addInput(graph, "x1")
        addConstant(graph, "bias", 1.0)
        addWeightedSum(
            graph,
            "sum",
            listOf(wi("x0", 0.25, "x0_to_sum"), wi("x1", 0.75, "x1_to_sum"), wi("bias", -1.0, "bias_to_sum")),
        )
        addActivation(graph, "relu", "sum", "relu", edgeId = "sum_to_relu")
        addOutput(graph, "out", "relu", "prediction", edgeId = "relu_to_out")
        expect(graph.incomingEdges("sum").size).toBe(3)
        expect(graph.topologicalSort().last()).toBe("out")
    }

    private fun xorNetworkHasHiddenOutputEdge() {
        expect(createXorNetwork().graph.edges.any { it.id == "h_or_to_out" }).toBeTrue()
    }
}
