// Test suite for neural-graph-vm.
//
// This suite runs on test-bootstrap's L0 runner (TAP v14), not on JUnit or
// kotlin.test: `gradle test` delegates to the `runTests` JavaExec task,
// which calls main() below.
package com.codingadventures.neuralgraphvm

import com.codingadventures.neuralnetwork.*
import com.codingadventures.testbootstrapkt.l0.L0Runner
import com.codingadventures.testbootstrapkt.l0.Suite
import com.codingadventures.testbootstrapkt.l0.Verdict
import com.codingadventures.testbootstrapkt.l0.expect
import kotlin.system.exitProcess

private fun tinyGraph(): NeuralGraph {
    val graph = createNeuralGraph("tiny")
    addInput(graph, "x0"); addInput(graph, "x1"); addConstant(graph, "bias", 1.0)
    addWeightedSum(graph, "sum", listOf(wi("x0", 0.25, "x0_to_sum"), wi("x1", 0.75, "x1_to_sum"), wi("bias", -1.0, "bias_to_sum")))
    addActivation(graph, "relu", "sum", "relu", edgeId = "sum_to_relu")
    addOutput(graph, "out", "relu", "prediction", edgeId = "relu_to_out")
    return graph
}

fun buildSuite(): Suite {
    val suite = Suite()

    suite.add("neural-graph-vm/runsTinyWeightedSum") {
        val out = runNeuralBytecodeForward(compileNeuralGraphToBytecode(tinyGraph()), mapOf("x0" to 4.0, "x1" to 8.0))["prediction"]!!
        expect(Math.abs(out - 6.0) <= 1e-9).toBeTrue()
        Verdict.Pass
    }

    suite.add("neural-graph-vm/runsXor") {
        val bytecode = compileNeuralNetworkToBytecode(createXorNetwork())
        for ((x0, x1, expected) in listOf(Triple(0.0,0.0,0.0), Triple(0.0,1.0,1.0), Triple(1.0,0.0,1.0), Triple(1.0,1.0,0.0))) {
            val prediction = runNeuralBytecodeForward(bytecode, mapOf("x0" to x0, "x1" to x1))["prediction"]!!
            expect(if (expected == 1.0) prediction > 0.99 else prediction < 0.01).toBeTrue()
        }
        Verdict.Pass
    }

    return suite
}

fun main(args: Array<String>) {
    exitProcess(L0Runner.runMain(buildSuite(), args))
}
