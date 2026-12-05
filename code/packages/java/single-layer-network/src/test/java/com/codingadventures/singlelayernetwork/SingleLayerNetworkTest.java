package com.codingadventures.singlelayernetwork;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

public final class SingleLayerNetworkTest {

    private SingleLayerNetworkTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void checkClose(double expected, double actual, double delta) {
        if (Double.isNaN(actual) || Math.abs(actual - expected) > delta) {
            throw new BootstrapAssertionError(
                "expected " + expected + " +/- " + delta + ", got " + actual);
        }
    }

    static void register(Suite suite) {
        suite.add("single_layer_network/one_epoch_exposes_matrix_gradients", ctx -> {
            TrainingStep step = SingleLayerNetwork.trainOneEpochWithMatrices(
                new double[][] {{1.0, 2.0}},
                new double[][] {{3.0, 5.0}},
                new double[][] {{0.0, 0.0}, {0.0, 0.0}},
                new double[] {0.0, 0.0},
                0.1,
                ActivationName.LINEAR
            );

            checkClose(-3.0, step.weightGradients()[0][0], 1.0e-6);
            checkClose(-10.0, step.weightGradients()[1][1], 1.0e-6);
            checkClose(0.3, step.nextWeights()[0][0], 1.0e-6);
            checkClose(1.0, step.nextWeights()[1][1], 1.0e-6);
            return Verdict.PASS;
        });

        suite.add("single_layer_network/fit_learns_m_inputs_to_n_outputs", ctx -> {
            SingleLayerNetwork model = new SingleLayerNetwork(3, 2);
            TrainingStep[] history = model.fit(
                new double[][] {{0.0, 0.0, 1.0}, {1.0, 2.0, 1.0}, {2.0, 1.0, 1.0}},
                new double[][] {{1.0, -1.0}, {3.0, 2.0}, {4.0, 1.0}},
                0.05,
                500
            );
            expect(history[history.length - 1].loss()).toBeLessThan(history[0].loss());
            expect(model.predict(new double[][] {{1.0, 1.0, 1.0}})[0].length).toBe(2);
            return Verdict.PASS;
        });
    }
}
