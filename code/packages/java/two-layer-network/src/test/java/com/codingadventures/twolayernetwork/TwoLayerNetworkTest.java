package com.codingadventures.twolayernetwork;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;

class TwoLayerNetworkTest {
    private static final double[][] INPUTS = {
        {0.0, 0.0},
        {0.0, 1.0},
        {1.0, 0.0},
        {1.0, 1.0}
    };
    private static final double[][] TARGETS = {{0.0}, {1.0}, {1.0}, {0.0}};

    private static void assertTrue(boolean condition, String message) {
        if (!condition) {
            throw new BootstrapAssertionError(message);
        }
    }

    private static void assertEqualsInt(int expected, int actual, String message) {
        if (expected != actual) {
            throw new BootstrapAssertionError(message + ": expected " + expected + ", got " + actual);
        }
    }

    static void register(Suite suite) {
        suite.add("forwardPassExposesHiddenActivations", ctx -> {
            var pass = TwoLayerNetwork.forward(INPUTS, TwoLayerNetwork.xorWarmStartParameters());

            expect(pass.hiddenActivations().length).toBe(4);
            expect(pass.hiddenActivations()[0].length).toBe(2);
            expect(pass.predictions()[1][0]).toBeGreaterThan(0.7);
            expect(pass.predictions()[0][0]).toBeLessThan(0.3);
            return Verdict.PASS;
        });

        suite.add("trainingStepExposesBothLayerGradients", ctx -> {
            var step = TwoLayerNetwork.trainOneEpoch(INPUTS, TARGETS, TwoLayerNetwork.xorWarmStartParameters(), 0.5);

            expect(step.inputToHiddenWeightGradients().length).toBe(2);
            expect(step.inputToHiddenWeightGradients()[0].length).toBe(2);
            expect(step.hiddenToOutputWeightGradients().length).toBe(2);
            expect(step.hiddenToOutputWeightGradients()[0].length).toBe(1);
            return Verdict.PASS;
        });

        suite.add("hiddenLayerTeachingExamplesRunOneTrainingStep", ctx -> {
            var cases = new ExampleCase[] {
                new ExampleCase("XNOR", INPUTS, new double[][]{{1.0}, {0.0}, {0.0}, {1.0}}, 3),
                new ExampleCase("absolute value", new double[][]{{-1.0}, {-0.5}, {0.0}, {0.5}, {1.0}}, new double[][]{{1.0}, {0.5}, {0.0}, {0.5}, {1.0}}, 4),
                new ExampleCase("piecewise pricing", new double[][]{{0.1}, {0.3}, {0.5}, {0.7}, {0.9}}, new double[][]{{0.12}, {0.25}, {0.55}, {0.88}, {0.88}}, 4),
                new ExampleCase("circle classifier", new double[][]{{0.0, 0.0}, {0.5, 0.0}, {1.0, 1.0}, {-0.5, 0.5}, {-1.0, 0.0}}, new double[][]{{1.0}, {1.0}, {0.0}, {1.0}, {0.0}}, 5),
                new ExampleCase("two moons", new double[][]{{1.0, 0.0}, {0.0, 0.5}, {0.5, 0.85}, {0.5, -0.35}, {-1.0, 0.0}, {2.0, 0.5}}, new double[][]{{0.0}, {1.0}, {0.0}, {1.0}, {0.0}, {1.0}}, 5),
                new ExampleCase("interaction features", new double[][]{{0.2, 0.25, 0.0}, {0.6, 0.5, 1.0}, {1.0, 0.75, 1.0}, {1.0, 1.0, 0.0}}, new double[][]{{0.08}, {0.72}, {0.96}, {0.76}}, 5),
            };

            for (var example : cases) {
                var step = TwoLayerNetwork.trainOneEpoch(
                    example.inputs,
                    example.targets,
                    sampleParameters(example.inputs[0].length, example.hiddenCount),
                    0.4
                );

                assertTrue(step.loss() >= 0.0, example.name);
                assertEqualsInt(example.inputs[0].length, step.inputToHiddenWeightGradients().length, example.name);
                assertEqualsInt(example.hiddenCount, step.hiddenToOutputWeightGradients().length, example.name);
            }
            return Verdict.PASS;
        });
    }

    private static TwoLayerNetwork.Parameters sampleParameters(int inputCount, int hiddenCount) {
        var inputToHidden = new double[inputCount][hiddenCount];
        for (var feature = 0; feature < inputCount; feature++) {
            for (var hidden = 0; hidden < hiddenCount; hidden++) {
                inputToHidden[feature][hidden] = 0.17 * (feature + 1) - 0.11 * (hidden + 1);
            }
        }

        var hiddenBiases = new double[hiddenCount];
        var hiddenToOutput = new double[hiddenCount][1];
        for (var hidden = 0; hidden < hiddenCount; hidden++) {
            hiddenBiases[hidden] = 0.05 * (hidden - 1);
            hiddenToOutput[hidden][0] = 0.13 * (hidden + 1) - 0.25;
        }

        return new TwoLayerNetwork.Parameters(inputToHidden, hiddenBiases, hiddenToOutput, new double[]{0.02});
    }

    private record ExampleCase(String name, double[][] inputs, double[][] targets, int hiddenCount) {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        register(suite);
        System.exit(L0Runner.runMain(suite, args));
    }
}
