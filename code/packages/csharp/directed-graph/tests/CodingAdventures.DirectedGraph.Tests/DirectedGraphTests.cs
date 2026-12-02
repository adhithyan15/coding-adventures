using System.Text;
using CodingAdventures.DirectedGraph;
using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.DirectedGraph.Tests;

/// <summary>
/// Standalone Level 0 TAP v14 test runner for <see cref="Graph"/>.
/// Exercises topological sorting and independent layer grouping without external test framework dependencies.
/// </summary>
public static class DirectedGraphTests
{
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

        suite.Add("directed-graph/topological-sort-orders-dependencies", _ =>
        {
            var graph = new Graph();
            graph.AddEdge("A", "B");
            graph.AddEdge("B", "C");

            Expect(graph.TopologicalSort()).ToEqual(new[] { "A", "B", "C" });
            return Verdict.Pass;
        });

        suite.Add("directed-graph/independent-groups-layers-diamond", _ =>
        {
            var graph = new Graph();
            graph.AddEdge("A", "B");
            graph.AddEdge("A", "C");
            graph.AddEdge("B", "D");
            graph.AddEdge("C", "D");

            var groups = graph.IndependentGroups();
            Expect(groups[0]).ToEqual(new[] { "A" });
            Expect(groups[1]).ToEqual(new[] { "B", "C" });
            Expect(groups[2]).ToEqual(new[] { "D" });
            return Verdict.Pass;
        });

        return suite;
    }
}
