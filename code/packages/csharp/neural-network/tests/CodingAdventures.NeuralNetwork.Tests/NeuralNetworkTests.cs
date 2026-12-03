using System.Text;
using CodingAdventures.NeuralNetwork;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.NeuralNetwork.Tests;

public static class NeuralNetworkTests
{
    public static void Register(Suite suite)
    {
        suite.Add("NeuralNetworkTests/BuildsTinyWeightedGraph", _ =>
        {
            var graph = NeuralNetworkPrimitives.CreateNeuralGraph("tiny");
            NeuralNetworkPrimitives.AddInput(graph, "x0");
            NeuralNetworkPrimitives.AddInput(graph, "x1");
            NeuralNetworkPrimitives.AddConstant(graph, "bias", 1.0);
            NeuralNetworkPrimitives.AddWeightedSum(graph, "sum", [NeuralNetworkPrimitives.Wi("x0", 0.25, "x0_to_sum"), NeuralNetworkPrimitives.Wi("x1", 0.75, "x1_to_sum"), NeuralNetworkPrimitives.Wi("bias", -1.0, "bias_to_sum")]);
            NeuralNetworkPrimitives.AddActivation(graph, "relu", "sum", "relu", edgeId: "sum_to_relu");
            NeuralNetworkPrimitives.AddOutput(graph, "out", "relu", "prediction", edgeId: "relu_to_out");
            Expect(graph.IncomingEdges("sum").Count).ToBe(3);
            Expect(graph.TopologicalSort().Last()).ToBe("out");
            return Verdict.Pass;
        });

        suite.Add("NeuralNetworkTests/XorNetworkHasHiddenOutputEdge", _ =>
        {
            Expect(NeuralNetworkPrimitives.CreateXorNetwork().Graph.Edges.Any(edge => edge.Id == "h_or_to_out")).ToBeTrue();
            return Verdict.Pass;
        });
    }

    public static int Main(string[] args)
    {
        try
        {
            Console.OutputEncoding = new UTF8Encoding(encoderShouldEmitUTF8Identifier: false);
        }
        catch (IOException)
        {
            // RunMain checks stdout usability cleanly below.
        }

        var suite = new Suite();
        Register(suite);
        return RunMain.Run(suite, args);
    }
}
