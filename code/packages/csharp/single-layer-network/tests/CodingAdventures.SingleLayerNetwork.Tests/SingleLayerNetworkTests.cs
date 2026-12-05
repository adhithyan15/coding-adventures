using System;
using System.IO;
using System.Text;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.SingleLayerNetwork.Tests;

public static class SingleLayerNetworkTests
{
    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
        }

        Suite suite = new();
        Register(suite, "one-epoch-exposes-matrix-gradients", OneEpochExposesMatrixGradients);
        Register(suite, "fit-learns-m-inputs-to-n-outputs", FitLearnsMInputsToNOutputs);
        return RunMain.Run(suite, args);
    }

    private static void Register(Suite suite, string id, Action body) =>
        suite.Add(id, _ =>
        {
            try
            {
                body();
                return Verdict.Pass;
            }
            catch (AssertionFailedException ex)
            {
                return Verdict.Fail(ex.FailureId, ex.Message);
            }
        });

    private static void OneEpochExposesMatrixGradients()
    {
        var step = SingleLayerNetwork.TrainOneEpochWithMatrices(
            [[1.0, 2.0]],
            [[3.0, 5.0]],
            [[0.0, 0.0], [0.0, 0.0]],
            [0.0, 0.0],
            0.1
        );

        Expect(step.Predictions).ToEqual(new[] { new[] { 0.0, 0.0 } });
        Expect(step.Errors).ToEqual(new[] { new[] { -3.0, -5.0 } });
        Expect(step.WeightGradients).ToEqual(new[] { new[] { -3.0, -5.0 }, new[] { -6.0, -10.0 } });
        Expect(step.NextWeights[0][0]).ToBeCloseTo(0.3, 6);
        Expect(step.NextWeights[1][1]).ToBeCloseTo(1.0, 6);
    }

    private static void FitLearnsMInputsToNOutputs()
    {
        var model = new SingleLayerNetwork(3, 2);
        var history = model.Fit(
            [[0.0, 0.0, 1.0], [1.0, 2.0, 1.0], [2.0, 1.0, 1.0]],
            [[1.0, -1.0], [3.0, 2.0], [4.0, 1.0]],
            0.05,
            500
        );
        Expect(history[^1].Loss).ToBeLessThan(history[0].Loss);
        Expect(model.Predict([[1.0, 1.0, 1.0]])[0]).ToHaveLength(2);
    }
}
