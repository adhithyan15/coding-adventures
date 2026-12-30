using CodingAdventures.TestBootstrap.L0;
using static CodingAdventures.TestBootstrap.L0.Assertions;

namespace CodingAdventures.Graph.Tests;

public static class GraphTests
{
    public static int Main(string[] args)
    {
        Suite suite = new();
        Register(suite);
        BipartiteTests.Register(suite);
        return RunMain.Run(suite, args);
    }

    private static void Check(Suite suite, string id, Action body)
    {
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
    }

    private static GraphRepr[] Representations() =>
        [GraphRepr.AdjacencyList, GraphRepr.AdjacencyMatrix];

    private static Graph<string> MakeGraph(GraphRepr repr)
    {
        var graph = new Graph<string>(repr);
        graph.AddEdge("London", "Paris", 300);
        graph.AddEdge("London", "Amsterdam", 520);
        graph.AddEdge("Paris", "Berlin", 878);
        graph.AddEdge("Amsterdam", "Berlin", 655);
        graph.AddEdge("Amsterdam", "Brussels", 180);
        return graph;
    }

    private static Graph<string> MakeTriangle(GraphRepr repr)
    {
        var graph = new Graph<string>(repr);
        graph.AddEdge("A", "B", 1);
        graph.AddEdge("B", "C", 1);
        graph.AddEdge("C", "A", 1);
        return graph;
    }

    private static Graph<string> MakePath(GraphRepr repr)
    {
        var graph = new Graph<string>(repr);
        graph.AddEdge("A", "B", 1);
        graph.AddEdge("B", "C", 1);
        return graph;
    }

    public static void Register(Suite suite)
    {
        Check(suite, "graph/construction-and-basic-node-operations-work", () =>
        {
            foreach (var repr in Representations())
            {
                var graph = new Graph<string>(repr);
                Expect(graph.Representation).ToBe(repr);
                Expect(graph.Size).ToBe(0);

                graph.AddNode("A");
                graph.AddNode("B");
                graph.AddNode("A");

                Expect(graph.HasNode("A")).ToBeTrue();
                Expect(new HashSet<string>(graph.Nodes()).SetEquals(["A", "B"])).ToBeTrue();
                Expect(graph.Size).ToBe(2);

                graph.RemoveNode("A");
                Expect(graph.HasNode("A")).ToBeFalse();
                Expect(graph.HasNode("B")).ToBeTrue();
            }
        });

        Check(suite, "graph/missing-nodes-and-edges-throw-helpful-errors", () =>
        {
            foreach (var repr in Representations())
            {
                var graph = new Graph<string>(repr);
                graph.AddNode("A");
                graph.AddNode("B");

                Expect(() => graph.RemoveNode("missing")).ToThrow<KeyNotFoundException>();
                Expect(() => graph.RemoveEdge("A", "B")).ToThrow<KeyNotFoundException>();
                Expect(() => graph.EdgeWeight("A", "B")).ToThrow<KeyNotFoundException>();
                Expect(() => graph.Neighbors("missing")).ToThrow<KeyNotFoundException>();
            }
        });

        Check(suite, "graph/edge-operations-remain-undirected-and-support-self-loops", () =>
        {
            foreach (var repr in Representations())
            {
                var graph = new Graph<string>(repr);
                graph.AddEdge("A", "B", 2.5);
                graph.AddEdge("A", "A", 0.0);

                Expect(graph.HasEdge("A", "B")).ToBeTrue();
                Expect(graph.HasEdge("B", "A")).ToBeTrue();
                Expect(graph.HasEdge("A", "A")).ToBeTrue();
                Expect(graph.EdgeWeight("B", "A")).ToBe(2.5);
                Expect(graph.EdgeWeight("A", "A")).ToBe(0.0);

                var neighbors = graph.Neighbors("A");
                Expect(neighbors).ToContain("A");
                Expect(neighbors).ToContain("B");

                graph.RemoveEdge("A", "B");
                Expect(graph.HasEdge("A", "B")).ToBeFalse();
                Expect(graph.HasNode("A")).ToBeTrue();
                Expect(graph.HasNode("B")).ToBeTrue();
            }
        });

        Check(suite, "graph/neighborhood-queries-and-edges-are-deterministic", () =>
        {
            foreach (var repr in Representations())
            {
                var graph = MakeGraph(repr);
                Expect(graph.Degree("Amsterdam")).ToBe(3);
                Expect(graph.Neighbors("Amsterdam")).ToEqual(new[] { "Berlin", "Brussels", "London" });

                var weighted = graph.NeighborsWeighted("Amsterdam");
                Expect(weighted["London"]).ToBe(520.0);
                Expect(weighted["Brussels"]).ToBe(180.0);

                var edges = graph.Edges();
                Expect(edges).ToHaveLength(5);
                Expect(edges.Contains(new WeightedEdge<string>("Amsterdam", "Brussels", 180))).ToBeTrue();
                Expect(edges.Contains(new WeightedEdge<string>("London", "Paris", 300))).ToBeTrue();
            }
        });

        Check(suite, "graph/traversals-visit-reachable-nodes-in-stable-order", () =>
        {
            foreach (var repr in Representations())
            {
                Expect(GraphAlgorithms.Bfs(MakePath(repr), "A")).ToEqual(new[] { "A", "B", "C" });
                Expect(GraphAlgorithms.Dfs(MakePath(repr), "A")).ToEqual(new[] { "A", "B", "C" });

                var graph = new Graph<string>(repr);
                graph.AddEdge("A", "B");
                graph.AddNode("C");

                Expect(GraphAlgorithms.Bfs(graph, "A")).ToEqual(new[] { "A", "B" });
                Expect(GraphAlgorithms.Dfs(graph, "A")).ToEqual(new[] { "A", "B" });
                Expect(() => GraphAlgorithms.Bfs(graph, "missing")).ToThrow<KeyNotFoundException>();
            }
        });

        Check(suite, "graph/connectivity-and-components-match-expectations", () =>
        {
            foreach (var repr in Representations())
            {
                Expect(GraphAlgorithms.IsConnected(MakeGraph(repr))).ToBeTrue();

                var graph = new Graph<string>(repr);
                graph.AddEdge("A", "B");
                graph.AddEdge("B", "C");
                graph.AddEdge("D", "E");
                graph.AddNode("F");

                Expect(GraphAlgorithms.IsConnected(graph)).ToBeFalse();

                var components = GraphAlgorithms.ConnectedComponents(graph);
                Expect(components).ToHaveLength(3);
                Expect(components.Any(component => component.SetEquals(["A", "B", "C"]))).ToBeTrue();
                Expect(components.Any(component => component.SetEquals(["D", "E"]))).ToBeTrue();
                Expect(components.Any(component => component.SetEquals(["F"]))).ToBeTrue();
            }
        });

        Check(suite, "graph/cycle-detection-matches-triangle-and-path-cases", () =>
        {
            foreach (var repr in Representations())
            {
                Expect(GraphAlgorithms.HasCycle(MakeTriangle(repr))).ToBeTrue();
                Expect(GraphAlgorithms.HasCycle(MakePath(repr))).ToBeFalse();
            }
        });

        Check(suite, "graph/shortest-path-chooses-the-correct-strategy", () =>
        {
            foreach (var repr in Representations())
            {
                Expect(GraphAlgorithms.ShortestPath(MakePath(repr), "A", "C")).ToEqual(new[] { "A", "B", "C" });

                var weighted = new Graph<string>(repr);
                weighted.AddEdge("A", "B", 1);
                weighted.AddEdge("B", "D", 10);
                weighted.AddEdge("A", "C", 3);
                weighted.AddEdge("C", "D", 3);

                Expect(GraphAlgorithms.ShortestPath(weighted, "A", "D")).ToEqual(new[] { "A", "C", "D" });
                Expect(GraphAlgorithms.ShortestPath(MakeGraph(repr), "London", "Berlin")).ToEqual(new[] { "London", "Amsterdam", "Berlin" });

                var disconnected = new Graph<string>(repr);
                disconnected.AddNode("A");
                disconnected.AddNode("B");
                Expect(GraphAlgorithms.ShortestPath(disconnected, "A", "B")).ToHaveLength(0);
                Expect(GraphAlgorithms.ShortestPath(disconnected, "A", "missing")).ToHaveLength(0);
            }
        });

        Check(suite, "graph/minimum-spanning-tree-returns-the-cheapest-connecting-edges", () =>
        {
            foreach (var repr in Representations())
            {
                var mst = GraphAlgorithms.MinimumSpanningTree(MakeGraph(repr));
                Expect(mst).ToHaveLength(4);
                Expect(mst.Sum(static edge => edge.Weight)).ToBe(1655.0);

                var triangle = GraphAlgorithms.MinimumSpanningTree(MakeTriangle(repr));
                Expect(triangle).ToHaveLength(2);
                Expect(triangle.Sum(static edge => edge.Weight)).ToBe(2.0);

                var disconnected = new Graph<string>(repr);
                disconnected.AddEdge("A", "B");
                disconnected.AddNode("C");
                Expect(() => GraphAlgorithms.MinimumSpanningTree(disconnected)).ToThrow<InvalidOperationException>();
            }
        });

        Check(suite, "graph/property-bags-track-graph-node-and-edge-metadata", () =>
        {
            foreach (var repr in Representations())
            {
                var graph = new Graph<string>(repr);

                graph.SetGraphProperty("name", "city-map");
                graph.SetGraphProperty("version", 1);
                Expect(graph.GraphProperties()["name"]).ToBe((object?)"city-map");
                Expect(graph.GraphProperties()["version"]).ToBe((object?)1);
                graph.RemoveGraphProperty("version");
                Expect(graph.GraphProperties().ContainsKey("version")).ToBeFalse();

                graph.AddNode("A", new Dictionary<string, object?> { ["kind"] = "input" });
                graph.AddNode("A", new Dictionary<string, object?> { ["trainable"] = false });
                graph.SetNodeProperty("A", "slot", 0);
                var nodeProperties = graph.NodeProperties("A");
                Expect(nodeProperties["kind"]).ToBe((object?)"input");
                Expect(nodeProperties["trainable"]).ToBe((object?)false);
                Expect(nodeProperties["slot"]).ToBe((object?)0);
                graph.RemoveNodeProperty("A", "slot");
                Expect(graph.NodeProperties("A").ContainsKey("slot")).ToBeFalse();

                graph.AddEdge("A", "B", 2.5, new Dictionary<string, object?> { ["role"] = "distance" });
                Expect(graph.EdgeProperties("B", "A")["role"]).ToBe((object?)"distance");
                Expect(graph.EdgeProperties("B", "A")["weight"]).ToBe((object?)2.5);
                graph.SetEdgeProperty("B", "A", "weight", 7.0);
                Expect(graph.EdgeWeight("A", "B")).ToBe(7.0);
                graph.SetEdgeProperty("A", "B", "trainable", true);
                graph.RemoveEdgeProperty("A", "B", "role");
                Expect(graph.EdgeProperties("A", "B")["trainable"]).ToBe((object?)true);
                Expect(graph.EdgeProperties("A", "B").ContainsKey("role")).ToBeFalse();

                graph.RemoveEdge("A", "B");
                Expect(() => graph.EdgeProperties("A", "B")).ToThrow<KeyNotFoundException>();
            }
        });

        Check(suite, "graph/numeric-nodes-are-supported", () =>
        {
            foreach (var repr in Representations())
            {
                var graph = new Graph<int>(repr);
                graph.AddEdge(1, 2);
                graph.AddEdge(2, 3);

                Expect(GraphAlgorithms.ShortestPath(graph, 1, 3)).ToEqual(new[] { 1, 2, 3 });
                Expect(GraphAlgorithms.IsConnected(graph)).ToBeTrue();
            }
        });

        Check(suite, "graph/graph-string-representation-includes-state", () =>
        {
            var graph = MakeGraph(GraphRepr.AdjacencyList);
            var text = graph.ToString();
            Expect(text).ToContain("Graph(nodes=5");
            Expect(text).ToContain("edges=5");
            Expect(text).ToContain("AdjacencyList");
        });
    }
}
