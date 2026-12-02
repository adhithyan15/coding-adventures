using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.TwoLayerNetwork.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="TwoLayerNetwork"/>.
/// Exercises forward propagation, backpropagation gradients, and teaching examples
/// without external test framework dependencies.
/// </summary>
public static class TwoLayerNetworkTests
{
    private static readonly double[][] Inputs =
    [
        [0.0, 0.0],
        [0.0, 1.0],
        [1.0, 0.0],
        [1.0, 1.0]
    ];

    private static readonly double[][] Targets = [[0.0], [1.0], [1.0], [0.0]];

    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain reports unusable standard output cleanly.
        }

        return RunMain.Run(BuildSuite(), args);
    }

    public static Suite BuildSuite()
    {
        Suite suite = new();

        suite.Add("two-layer-network/forward-pass-exposes-hidden-activations", _ =>
        {
            var pass = TwoLayerNetwork.Forward(Inputs, TwoLayerNetwork.XorWarmStartParameters());

            Expect(pass.HiddenActivations).ToHaveLength(4);
            Expect(pass.HiddenActivations[0]).ToHaveLength(2);
            Expect(pass.Predictions[1][0]).ToBeGreaterThan(0.7);
            Expect(pass.Predictions[0][0]).ToBeLessThan(0.3);
            return Verdict.Pass;
        });

        suite.Add("two-layer-network/training-step-exposes-both-layer-gradients", _ =>
        {
            var step = TwoLayerNetwork.TrainOneEpoch(Inputs, Targets, TwoLayerNetwork.XorWarmStartParameters(), 0.5);

            Expect(step.InputToHiddenWeightGradients).ToHaveLength(2);
            Expect(step.InputToHiddenWeightGradients[0]).ToHaveLength(2);
            Expect(step.HiddenToOutputWeightGradients).ToHaveLength(2);
            Expect(step.HiddenToOutputWeightGradients[0]).ToHaveLength(1);
            return Verdict.Pass;
        });

        suite.Add("two-layer-network/hidden-layer-teaching-examples-run-one-training-step", _ =>
        {
            var cases = new (string Name, double[][] Inputs, double[][] Targets, int HiddenCount)[]
            {
                ("XNOR", Inputs, [[1.0], [0.0], [0.0], [1.0]], 3),
                ("absolute value", [[-1.0], [-0.5], [0.0], [0.5], [1.0]], [[1.0], [0.5], [0.0], [0.5], [1.0]], 4),
                ("piecewise pricing", [[0.1], [0.3], [0.5], [0.7], [0.9]], [[0.12], [0.25], [0.55], [0.88], [0.88]], 4),
                ("circle classifier", [[0.0, 0.0], [0.5, 0.0], [1.0, 1.0], [-0.5, 0.5], [-1.0, 0.0]], [[1.0], [1.0], [0.0], [1.0], [0.0]], 5),
                ("two moons", [[1.0, 0.0], [0.0, 0.5], [0.5, 0.85], [0.5, -0.35], [-1.0, 0.0], [2.0, 0.5]], [[0.0], [1.0], [0.0], [1.0], [0.0], [1.0]], 5),
                ("interaction features", [[0.2, 0.25, 0.0], [0.6, 0.5, 1.0], [1.0, 0.75, 1.0], [1.0, 1.0, 0.0]], [[0.08], [0.72], [0.96], [0.76]], 5),
            };

            foreach (var item in cases)
            {
                var step = TwoLayerNetwork.TrainOneEpoch(item.Inputs, item.Targets, SampleParameters(item.Inputs[0].Length, item.HiddenCount), 0.4);

                Expect(step.Loss).ToBeGreaterThanOrEqual(0.0);
                Expect(step.InputToHiddenWeightGradients).ToHaveLength(item.Inputs[0].Length);
                Expect(step.HiddenToOutputWeightGradients).ToHaveLength(item.HiddenCount);
            }

            return Verdict.Pass;
        });

        return suite;
    }

    private static Parameters SampleParameters(int inputCount, int hiddenCount)
    {
        var inputToHidden = new double[inputCount][];
        for (var feature = 0; feature < inputCount; feature++)
        {
            inputToHidden[feature] = new double[hiddenCount];
            for (var hidden = 0; hidden < hiddenCount; hidden++)
            {
                inputToHidden[feature][hidden] = 0.17 * (feature + 1) - 0.11 * (hidden + 1);
            }
        }

        var hiddenBiases = new double[hiddenCount];
        var hiddenToOutput = new double[hiddenCount][];
        for (var hidden = 0; hidden < hiddenCount; hidden++)
        {
            hiddenBiases[hidden] = 0.05 * (hidden - 1);
            hiddenToOutput[hidden] = [0.13 * (hidden + 1) - 0.25];
        }

        return new Parameters(inputToHidden, hiddenBiases, hiddenToOutput, [0.02]);
    }
}
