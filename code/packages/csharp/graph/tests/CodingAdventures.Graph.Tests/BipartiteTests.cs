using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Graph.Tests;

public static class BipartiteTests
{
    private static void Check(Suite suite, string id, Action body) => suite.Add(id, _ =>
    {
        try { body(); return Verdict.Pass; }
        catch (AssertionFailedException ex) { return Verdict.Fail(ex.FailureId, ex.Message); }
    });

    private static readonly GraphRepr[] Reprs = [GraphRepr.AdjacencyList, GraphRepr.AdjacencyMatrix];

    // Independent finite oracle: enumerate every two-color assignment on a
    // model edge set, without calling the production traversal or Neighbors.
    private static bool Oracle(int count, IEnumerable<(int A, int B)> edges)
    {
        var pairs = edges.ToArray();
        for (var mask = 0; mask < 1 << count; mask++)
            if (pairs.All(pair => ((mask >> pair.A) & 1) != ((mask >> pair.B) & 1))) return true;
        return false;
    }

    private static bool MatchesOracle(bool result, int count, IEnumerable<(int A, int B)> edges) =>
        result == Oracle(count, edges);

    private static void AssertMatchesOracle(bool result, int count, IEnumerable<(int A, int B)> edges) =>
        Expect(MatchesOracle(result, count, edges)).ToBeTrue();

    private static Graph<int> Build(int count, IEnumerable<(int A, int B)> edges, GraphRepr repr)
    {
        var graph = new Graph<int>(repr);
        for (var node = 0; node < count; node++) graph.AddNode(node);
        foreach (var (a, b) in edges) graph.AddEdge(a, b, 0);
        return graph;
    }

    private sealed record EqualLabel(int Value);

    public static void Register(Suite suite)
    {
        Check(suite, "graph/bipartite-boundaries-both-representations", () =>
        {
            foreach (var repr in Reprs)
            {
                var graph = new Graph<int>(repr);
                Expect(GraphAlgorithms.IsBipartite(graph)).ToBeTrue();
                graph.AddNode(99);
                graph.AddEdge(1, 2, 0);
                graph.AddEdge(2, 3, 0);
                graph.AddEdge(3, 4, 0);
                graph.AddEdge(4, 1, 0);
                var beforeNodes = graph.Nodes().ToHashSet();
                var beforeEdges = graph.Edges().ToArray();
                Expect(GraphAlgorithms.IsBipartite(graph)).ToBeTrue();
                Expect(GraphAlgorithms.IsBipartite(graph)).ToBeTrue();
                Expect(graph.Nodes().ToHashSet().SetEquals(beforeNodes)).ToBeTrue();
                Expect(graph.Edges().SequenceEqual(beforeEdges)).ToBeTrue();
                graph.AddEdge(1, 3, 0);
                Expect(GraphAlgorithms.IsBipartite(graph)).ToBeFalse();
                graph.RemoveEdge(1, 3);
                Expect(GraphAlgorithms.IsBipartite(graph)).ToBeTrue();
                graph.AddEdge(1, 3, 0);
                Expect(GraphAlgorithms.IsBipartite(graph)).ToBeFalse();
                graph.RemoveEdge(1, 3);
                graph.AddEdge(99, 99, 0);
                Expect(GraphAlgorithms.IsBipartite(graph)).ToBeFalse();
                graph.RemoveEdge(99, 99);
                Expect(GraphAlgorithms.IsBipartite(graph)).ToBeTrue();
                Expect(graph.EdgeWeight(1, 2)).ToBe(0.0);
            }
        });

        Check(suite, "graph/bipartite-default-generic-equality", () =>
        {
            foreach (var repr in Reprs)
            {
                var graph = new Graph<EqualLabel>(repr);
                graph.AddEdge(new(1), new(2), 0);
                graph.AddEdge(new(2), new(3), 0);
                graph.AddEdge(new(3), new(1), 0);
                Expect(graph.Size).ToBe(3);
                Expect(GraphAlgorithms.IsBipartite(graph)).ToBeFalse();
                graph.RemoveEdge(new(1), new(3));
                Expect(GraphAlgorithms.IsBipartite(graph)).ToBeTrue();
            }
        });

        Check(suite, "graph/bipartite-finite-two-color-assignment-oracle", () =>
        {
            foreach (var repr in Reprs)
            for (var count = 0; count <= 4; count++)
            {
                var possible = new List<(int A, int B)>();
                for (var a = 0; a < count; a++)
                for (var b = a; b < count; b++) possible.Add((a, b));
                for (var bits = 0; bits < 1 << possible.Count; bits++)
                {
                    var edges = possible.Where((_, i) => (bits & (1 << i)) != 0).ToArray();
                    AssertMatchesOracle(GraphAlgorithms.IsBipartite(Build(count, edges, repr)), count, edges);
                }
            }
        });

        Check(suite, "graph/bipartite-seeded-replay-with-removals", () =>
        {
            foreach (var repr in Reprs)
            for (var seed = 0; seed < 32; seed++)
            {
                var random = new Random(seed);
                var graph = new Graph<int>(repr);
                var nodes = new HashSet<int>();
                var edges = new HashSet<(int A, int B)>();
                for (var step = 0; step < 64; step++)
                {
                    var a = random.Next(6);
                    var b = random.Next(6);
                    var pair = (Math.Min(a, b), Math.Max(a, b));
                    switch (random.Next(4))
                    {
                        case 0: graph.AddNode(a); nodes.Add(a); break;
                        case 1:
                            if (nodes.Remove(a)) graph.RemoveNode(a);
                            edges.RemoveWhere(edge => edge.A == a || edge.B == a);
                            break;
                        case 2: graph.AddEdge(a, b, 0); nodes.Add(a); nodes.Add(b); edges.Add(pair); break;
                        case 3: if (edges.Remove(pair)) graph.RemoveEdge(a, b); break;
                    }
                    var mapping = nodes.Order().Select((node, i) => (node, i)).ToDictionary(x => x.node, x => x.i);
                    var modelEdges = edges.Select(edge => (mapping[edge.A], mapping[edge.B])).ToArray();
                    try { AssertMatchesOracle(GraphAlgorithms.IsBipartite(graph), mapping.Count, modelEdges); }
                    catch (AssertionFailedException ex)
                    { throw new AssertionFailedException($"bipartite replay mismatch repr={repr} seed={seed} step={step}: {ex.Message}"); }
                }
            }
        });

        Check(suite, "graph/bipartite-deep-path-iterative", () =>
        {
            foreach (var (repr, length) in new[] { (GraphRepr.AdjacencyList, 10000), (GraphRepr.AdjacencyMatrix, 128) })
            {
                var graph = new Graph<int>(repr);
                for (var node = 1; node < length; node++) graph.AddEdge(node - 1, node, 0);
                Expect(GraphAlgorithms.IsBipartite(graph)).ToBeTrue();
            }
        });

        Check(suite, "graph/bipartite-always-true-mutant-rejected-by-oracle", () =>
        {
            var triangle = new[] { (0, 1), (1, 2), (0, 2) };
            AssertMatchesOracle(GraphAlgorithms.IsBipartite(Build(3, triangle, GraphRepr.AdjacencyList)), 3, triangle);
            Expect(() => AssertMatchesOracle(true, 3, triangle)).ToThrow<AssertionFailedException>();
        });
    }
}
