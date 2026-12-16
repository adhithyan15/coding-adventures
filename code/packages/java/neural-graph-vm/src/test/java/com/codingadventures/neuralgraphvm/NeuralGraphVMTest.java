package com.codingadventures.neuralgraphvm;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import com.codingadventures.neuralnetwork.NeuralNetwork;
import java.util.List;
import java.util.Map;

public final class NeuralGraphVMTest {

    private NeuralGraphVMTest() {}

    @FunctionalInterface
    private interface Body {
        void run() throws Exception;
    }

    public static void main(String[] args) {
        Suite suite = new Suite();
        add(suite, "runsTinyWeightedSum", NeuralGraphVMTest::runsTinyWeightedSum);
        add(suite, "runsXor", NeuralGraphVMTest::runsXor);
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

    /** JUnit's assertEquals(expected, actual, delta): |actual - expected| <= delta. */
    private static void expectNear(double actual, double expected, double delta) {
        expect(Math.abs(actual - expected) <= delta).toBeTrue();
    }

    private static NeuralNetwork.Graph tinyGraph() {
        var graph = NeuralNetwork.createNeuralGraph("tiny");
        NeuralNetwork.addInput(graph, "x0");
        NeuralNetwork.addInput(graph, "x1");
        NeuralNetwork.addConstant(graph, "bias", 1.0);
        NeuralNetwork.addWeightedSum(graph, "sum", List.of(NeuralNetwork.wi("x0", 0.25, "x0_to_sum"), NeuralNetwork.wi("x1", 0.75, "x1_to_sum"), NeuralNetwork.wi("bias", -1.0, "bias_to_sum")));
        NeuralNetwork.addActivation(graph, "relu", "sum", "relu", Map.of(), "sum_to_relu");
        NeuralNetwork.addOutput(graph, "out", "relu", "prediction", Map.of(), "relu_to_out");
        return graph;
    }

    static void runsTinyWeightedSum() throws Exception {
        var outputs = NeuralGraphVM.runNeuralBytecodeForward(NeuralGraphVM.compileNeuralGraphToBytecode(tinyGraph()), Map.of("x0", 4.0, "x1", 8.0));
        expectNear(outputs.get("prediction"), 6.0, 1e-9);
    }

    static void runsXor() throws Exception {
        var bytecode = NeuralGraphVM.compileNeuralNetworkToBytecode(NeuralNetwork.createXorNetwork());
        for (double[] c : new double[][]{{0,0,0},{0,1,1},{1,0,1},{1,1,0}}) {
            double prediction = NeuralGraphVM.runNeuralBytecodeForward(bytecode, Map.of("x0", c[0], "x1", c[1])).get("prediction");
            expect(c[2] == 1.0 ? prediction > 0.99 : prediction < 0.01).toBeTrue();
        }
    }
}
