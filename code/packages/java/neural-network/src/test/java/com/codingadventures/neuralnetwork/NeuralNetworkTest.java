package com.codingadventures.neuralnetwork;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;
import java.util.Map;

final class NeuralNetworkTest {

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    static void register(Suite suite) {
        addCheck(suite, "neuralNetwork/buildsTinyWeightedGraph", NeuralNetworkTest::buildsTinyWeightedGraph);
        addCheck(suite, "neuralNetwork/xorNetworkHasHiddenOutputEdge", NeuralNetworkTest::xorNetworkHasHiddenOutputEdge);
    }

    private static void addCheck(Suite suite, String id, Runnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(
                                FailureIds.NOT_DEEP_EQUAL,
                                e.getMessage() == null ? "assertion failed" : e.getMessage());
                    }
                });
    }

    static void buildsTinyWeightedGraph() {
        var graph = NeuralNetwork.createNeuralGraph("tiny");
        NeuralNetwork.addInput(graph, "x0");
        NeuralNetwork.addInput(graph, "x1");
        NeuralNetwork.addConstant(graph, "bias", 1.0);
        NeuralNetwork.addWeightedSum(
                graph,
                "sum",
                List.of(
                        NeuralNetwork.wi("x0", 0.25, "x0_to_sum"),
                        NeuralNetwork.wi("x1", 0.75, "x1_to_sum"),
                        NeuralNetwork.wi("bias", -1.0, "bias_to_sum")));
        NeuralNetwork.addActivation(graph, "relu", "sum", "relu", Map.of(), "sum_to_relu");
        NeuralNetwork.addOutput(graph, "out", "relu", "prediction", Map.of(), "relu_to_out");
        expect(graph.incomingEdges("sum").size()).toBe(3);
        expect(graph.topologicalSort().getLast()).toBe("out");
    }

    static void xorNetworkHasHiddenOutputEdge() {
        expect(NeuralNetwork.createXorNetwork().graph().edges().stream()
                .anyMatch(edge -> edge.id().equals("h_or_to_out")))
                .toBeTrue();
    }
}
