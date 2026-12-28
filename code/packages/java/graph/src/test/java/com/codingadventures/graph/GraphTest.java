package com.codingadventures.graph;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Random;
import java.util.Set;

public final class GraphTest {

    private GraphTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "undirectedEdgesAreSymmetric", GraphTest::undirectedEdgesAreSymmetric);
        test(suite, "traversalsUseSharedHelpers", GraphTest::traversalsUseSharedHelpers);
        test(suite, "connectedComponentsSplitDisconnectedSubgraphs", GraphTest::connectedComponentsSplitDisconnectedSubgraphs);
        test(suite, "removingMissingNodeThrows", GraphTest::removingMissingNodeThrows);
        test(suite, "propertyBagsTrackGraphNodeAndEdgeMetadata", GraphTest::propertyBagsTrackGraphNodeAndEdgeMetadata);
        test(suite, "edgeWeightsHaveFiniteNonnegativeDomain", GraphTest::edgeWeightsHaveFiniteNonnegativeDomain);
        test(suite, "invalidEdgeWeightsAreRejectedAtomically", GraphTest::invalidEdgeWeightsAreRejectedAtomically);
        test(suite, "seededWeightUpdateHistoryMatchesBoundedModel", GraphTest::seededWeightUpdateHistoryMatchesBoundedModel);
        test(suite, "missingEdgeWinsOverWeightTypeAndValueErrors", GraphTest::missingEdgeWinsOverWeightTypeAndValueErrors);
        test(suite, "nulInNodeNamesDoesNotAliasEdgeProperties", GraphTest::nulInNodeNamesDoesNotAliasEdgeProperties);
        test(suite, "shortestPathsHandleDeterminismAndNumericBoundaries", GraphTest::shortestPathsHandleDeterminismAndNumericBoundaries);
        test(suite, "shortestPathPrecedenceAndBoundedOracle", GraphTest::shortestPathPrecedenceAndBoundedOracle);
        test(suite, "minimumSpanningForestResultEnforcesFiniteSumInvariant", GraphTest::minimumSpanningForestResultEnforcesFiniteSumInvariant);
        test(suite, "minimumSpanningForestBoundariesAndDeterminism", GraphTest::minimumSpanningForestBoundariesAndDeterminism);
        test(suite, "minimumSpanningForestMatchesExhaustiveOracle", GraphTest::minimumSpanningForestMatchesExhaustiveOracle);
        test(suite, "minimumSpanningForestSeededHistories", GraphTest::minimumSpanningForestSeededHistories);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(
                id,
                ctx -> {
                    try {
                        body.run();
                        return Verdict.PASS;
                    } catch (BootstrapAssertionError e) {
                        return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
                    } catch (RuntimeException | Error e) {
                        throw e;
                    } catch (Throwable t) {
                        throw new AssertionError(t);
                    }
                });
    }

    private static void undirectedEdgesAreSymmetric() {
        Graph graph = new Graph();
        graph.addEdge("A", "B", 2.5);

        expect(graph.hasEdge("A", "B")).toBeTrue();
        expect(graph.hasEdge("B", "A")).toBeTrue();
        expect(graph.edgeWeight("A", "B")).toBe(2.5);
        expect(graph.edgeWeight("B", "A")).toBe(2.5);
    }

    private static void traversalsUseSharedHelpers() {
        Graph graph = new Graph();
        graph.addEdge("A", "B");
        graph.addEdge("B", "C");
        graph.addEdge("A", "D");

        expect(graph.breadthFirst("A")).toEqual(List.of("A", "B", "D", "C"));
        expect(graph.depthFirst("A")).toEqual(List.of("A", "B", "C", "D"));
    }

    private static void connectedComponentsSplitDisconnectedSubgraphs() {
        Graph graph = new Graph();
        graph.addEdge("A", "B");
        graph.addEdge("C", "D");
        graph.addNode("E");

        List<Set<String>> components = graph.connectedComponents();
        expect(components.size()).toBe(3);
        expect(components.get(0)).toBe(Set.of("A", "B"));
        expect(components.get(1)).toBe(Set.of("C", "D"));
        expect(components.get(2)).toBe(Set.of("E"));
        expect(graph.isConnected()).toBeFalse();
    }

    private static void removingMissingNodeThrows() {
        Graph graph = new Graph();
        expectThrown(() -> graph.removeNode("missing")).toThrow(NodeNotFoundError.class);
    }

    private static void propertyBagsTrackGraphNodeAndEdgeMetadata() {
        Graph graph = new Graph();

        graph.setGraphProperty("name", "city-map");
        graph.setGraphProperty("version", 1);
        expect(graph.graphProperties().get("name")).toBe("city-map");
        expect(graph.graphProperties().get("version")).toBe(1);
        graph.removeGraphProperty("version");
        expect(graph.graphProperties().containsKey("version")).toBeFalse();

        graph.addNode("A", Map.of("kind", "input"));
        graph.addNode("A", Map.of("trainable", false));
        graph.setNodeProperty("A", "slot", 0);
        expect(graph.nodeProperties("A").get("kind")).toBe("input");
        expect(graph.nodeProperties("A").get("trainable")).toBe(false);
        expect(graph.nodeProperties("A").get("slot")).toBe(0);
        graph.removeNodeProperty("A", "slot");
        expect(graph.nodeProperties("A").containsKey("slot")).toBeFalse();

        graph.addEdge("A", "B", 2.5, Map.of("role", "distance"));
        expect(graph.edgeProperties("B", "A").get("role")).toBe("distance");
        expect(graph.edgeProperties("B", "A").get("weight")).toBe(2.5);
        graph.setEdgeProperty("B", "A", "weight", 7.0);
        expect(graph.edgeWeight("A", "B")).toBe(7.0);
        graph.setEdgeProperty("A", "B", "trainable", true);
        graph.removeEdgeProperty("A", "B", "role");
        expect(graph.edgeProperties("A", "B").get("trainable")).toBe(true);
        expect(graph.edgeProperties("A", "B").containsKey("role")).toBeFalse();

        graph.removeEdge("A", "B");
        expectThrown(() -> graph.edgeProperties("A", "B")).toThrow(EdgeNotFoundError.class);
    }

    private static void edgeWeightsHaveFiniteNonnegativeDomain() {
        Graph graph = new Graph();
        graph.addEdge("zero", "to-zero", 0.0);
        graph.addEdge("max", "to-max", Double.MAX_VALUE, Map.of("kind", "maximum"));
        expect(graph.edgeWeight("zero", "to-zero")).toBe(0.0);
        expect(graph.edgeWeight("max", "to-max")).toBe(Double.MAX_VALUE);

        graph.setEdgeProperty("zero", "to-zero", "weight", 0);
        graph.setEdgeProperty("max", "to-max", "weight", Double.MAX_VALUE);
        expect(graph.edgeWeight("zero", "to-zero")).toBe(0.0);
        expect(graph.edgeWeight("max", "to-max")).toBe(Double.MAX_VALUE);
        graph.setEdgeProperty("zero", "to-zero", "same-repr", "weight");
        expect(graph.edgeProperties("zero", "to-zero").get("same-repr")).toBe("weight");

        String nulLeftOne = "a\0b";
        String nulRightOne = "c";
        String nulLeftTwo = "a";
        String nulRightTwo = "b\0c";
        graph.addEdge(nulLeftOne, nulRightOne, 0.0, Map.of("tag", "one"));
        graph.addEdge(nulLeftTwo, nulRightTwo, Double.MAX_VALUE, Map.of("tag", "two"));
        expect(graph.edgeProperties(nulLeftOne, nulRightOne).get("tag")).toBe("one");
        expect(graph.edgeProperties(nulLeftTwo, nulRightTwo).get("tag")).toBe("two");
    }

    private static void invalidEdgeWeightsAreRejectedAtomically() {
        double[] invalid = {-1.0, Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY};
        for (double weight : invalid) {
            Graph graph = new Graph();
            graph.addNode("existing");
            graph.addEdge("existing", "neighbor", 3.0, Map.of("role", "kept"));
            List<String> nodesBefore = graph.nodes();
            int edgeCountBefore = graph.edges().size();
            double edgeWeightBefore = graph.edgeWeight("existing", "neighbor");
            Map<String, Object> propertiesBefore = graph.edgeProperties("existing", "neighbor");

            expectThrown(() -> graph.addEdge("new-left", "new-right", weight))
                    .toThrow(IllegalArgumentException.class);
            expect(graph.nodes()).toEqual(nodesBefore);
            expect(graph.edges().size()).toBe(edgeCountBefore);
            expect(graph.edgeWeight("existing", "neighbor")).toBe(edgeWeightBefore);
            expectThrown(() -> graph.addEdge("new-left", "new-right", weight, Map.of("x", 1)))
                    .toThrow(IllegalArgumentException.class);
            expect(graph.nodes()).toEqual(nodesBefore);
            expect(graph.edges().size()).toBe(edgeCountBefore);
            expect(graph.edgeWeight("existing", "neighbor")).toBe(edgeWeightBefore);

            expectThrown(() -> graph.setEdgeProperty("existing", "neighbor", "weight", weight))
                    .toThrow(IllegalArgumentException.class);
            expect(graph.nodes()).toEqual(nodesBefore);
            expect(graph.edges().size()).toBe(edgeCountBefore);
            expect(graph.edgeWeight("existing", "neighbor")).toBe(edgeWeightBefore);
            expect(graph.edgeProperties("existing", "neighbor")).toEqual(propertiesBefore);

            expectThrown(() -> graph.addEdge("existing", "neighbor", weight, Map.of("role", "changed")))
                    .toThrow(IllegalArgumentException.class);
            expect(graph.edgeWeight("existing", "neighbor")).toBe(edgeWeightBefore);
            expect(graph.edgeProperties("existing", "neighbor")).toEqual(propertiesBefore);
        }

        Graph graph = new Graph();
        expectThrown(() -> graph.setEdgeProperty("missing", "edge", "weight", "bad"))
                .toThrow(EdgeNotFoundError.class);
        expectThrown(() -> graph.setEdgeProperty("missing", "edge", "weight", -1.0))
                .toThrow(EdgeNotFoundError.class);
        expectThrown(() -> graph.setEdgeProperty("missing", "edge", "weight", Double.NaN))
                .toThrow(EdgeNotFoundError.class);
        expect(graph.nodes()).toEqual(List.of());
        expect(graph.edges().size()).toBe(0);
    }

    private static void seededWeightUpdateHistoryMatchesBoundedModel() {
        Graph graph = new Graph();
        graph.addEdge("model-left", "model-right", 1.0);
        double modelWeight = 1.0;
        double[] candidates = {-1.0, Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY,
                0.0, Double.MAX_VALUE, 0.25, 12.5};
        Random random = new Random(0x574549474854L);

        for (int step = 0; step < 64; step++) {
            double candidate = candidates[random.nextInt(candidates.length)];
            boolean valid = Double.isFinite(candidate) && candidate >= 0.0;
            if (valid) {
                graph.setEdgeProperty("model-right", "model-left", "weight", candidate);
                modelWeight = candidate;
            } else {
                expectThrown(() -> graph.setEdgeProperty("model-left", "model-right", "weight", candidate))
                        .toThrow(IllegalArgumentException.class);
            }
            expect(graph.edgeWeight("model-left", "model-right")).toBe(modelWeight);
            expect(graph.edgeWeight("model-right", "model-left")).toBe(modelWeight);
            expect(graph.edges().size()).toBe(1);
        }
    }

    private static void missingEdgeWinsOverWeightTypeAndValueErrors() {
        Graph graph = new Graph();
        expectThrown(() -> graph.setEdgeProperty("absent", "edge", "weight", "not a number"))
                .toThrow(EdgeNotFoundError.class);
        expectThrown(() -> graph.setEdgeProperty("absent", "edge", "weight", Double.NEGATIVE_INFINITY))
                .toThrow(EdgeNotFoundError.class);
        graph.addEdge("present", "edge", 2.0, Map.of("role", "preserved"));
        Map<String, Object> propertiesBefore = graph.edgeProperties("present", "edge");
        expectThrown(() -> graph.setEdgeProperty("present", "edge", "weight", "bad"))
                .toThrow(IllegalArgumentException.class);
        expect(graph.edgeWeight("present", "edge")).toBe(2.0);
        expect(graph.edgeProperties("present", "edge")).toEqual(propertiesBefore);
    }

    private static void nulInNodeNamesDoesNotAliasEdgeProperties() {
        Graph graph = new Graph();
        String firstLeft = "a\0b";
        String firstRight = "c";
        String secondLeft = "a";
        String secondRight = "b\0c";

        // These distinct canonical endpoint pairs collided when joined with NUL.
        graph.addEdge(firstLeft, firstRight, 2.5, Map.of("role", "first"));
        graph.addEdge(secondLeft, secondRight, 7.5, Map.of("role", "second"));

        expect(graph.edgeProperties(firstRight, firstLeft).get("role")).toBe("first");
        expect(graph.edgeProperties(firstRight, firstLeft).get("weight")).toBe(2.5);
        expect(graph.edgeProperties(secondRight, secondLeft).get("role")).toBe("second");
        expect(graph.edgeProperties(secondRight, secondLeft).get("weight")).toBe(7.5);

        graph.setEdgeProperty(firstRight, firstLeft, "role", "updated-first");
        graph.setEdgeProperty(secondRight, secondLeft, "weight", 9.5);
        expect(graph.edgeProperties(firstLeft, firstRight).get("role")).toBe("updated-first");
        expect(graph.edgeWeight(firstLeft, firstRight)).toBe(2.5);
        expect(graph.edgeWeight(secondLeft, secondRight)).toBe(9.5);

        graph.removeEdgeProperty(secondRight, secondLeft, "role");
        expect(graph.edgeProperties(firstLeft, firstRight).get("role")).toBe("updated-first");
        expect(graph.edgeProperties(secondLeft, secondRight).containsKey("role")).toBeFalse();

        expect(graph.edges().size()).toBe(2);
        graph.removeNode(firstLeft);
        expect(graph.hasEdge(firstLeft, firstRight)).toBeFalse();
        expect(graph.edgeProperties(secondLeft, secondRight).get("weight")).toBe(9.5);
        expect(graph.edges().size()).toBe(1);
    }

    private static void shortestPathsHandleDeterminismAndNumericBoundaries() {
        Graph graph = new Graph();
        graph.addEdge("s", "b", 1.0);
        graph.addEdge("s", "a", 1.0);
        graph.addEdge("b", "t", 1.0);
        graph.addEdge("a", "t", 1.0);
        graph.addEdge("s", "s", 0.0);
        expect(ShortestPaths.shortestPath(graph, "s", "t").path()).toEqual(List.of("s", "b", "t"));
        expect(ShortestPaths.shortestPath(graph, "s", "t").distance().getAsDouble()).toBe(2.0);
        expect(ShortestPaths.shortestPath(graph, "s", "s").path()).toEqual(List.of("s"));
        expect(ShortestPaths.shortestPath(graph, "s", "s").distance().getAsDouble()).toBe(0.0);

        Graph max = new Graph();
        max.addEdge("s", "t", Double.MAX_VALUE);
        ShortestPathResult maxResult = ShortestPaths.shortestPath(max, "s", "t");
        expect(maxResult.status()).toBe(ShortestPathResult.Status.FINITE);
        expect(maxResult.distance().getAsDouble()).toBe(Double.MAX_VALUE);

        Graph overflow = new Graph();
        overflow.addEdge("s", "m", Double.MAX_VALUE);
        overflow.addEdge("m", "t", Double.MAX_VALUE);
        expect(ShortestPaths.shortestPath(overflow, "s", "t").status()).toBe(ShortestPathResult.Status.OVERFLOW);
        overflow.addEdge("s", "t", Double.MAX_VALUE);
        expect(ShortestPaths.shortestPath(overflow, "s", "t").status()).toBe(ShortestPathResult.Status.FINITE);
        expect(ShortestPaths.shortestPath(overflow, "s", "t").distance().getAsDouble()).toBe(Double.MAX_VALUE);
        overflow.addNode("island");
        expect(ShortestPaths.shortestPath(overflow, "s", "island").status()).toBe(ShortestPathResult.Status.DISCONNECTED);
    }

    private static void shortestPathPrecedenceAndBoundedOracle() {
        Graph missing = new Graph();
        expectThrown(() -> ShortestPaths.shortestPath(missing, "absent-start", "absent-end"))
                .toThrow(NodeNotFoundError.class);
        Graph graph = new Graph();
        String[] nodes = {"a", "b", "c", "d"};
        for (String node : nodes) graph.addNode(node);
        Random random = new Random(0x53504154484f5241L);
        double[] weights = {0.0, 1.0, 2.0, Double.MAX_VALUE, Double.MAX_VALUE / 2.0};
        // Byte-action histories mutate an undirected graph, including loops, updates,
        // removals and invalid ingress. Compare every ordered query with simple paths.
        for (int step = 0; step < 96; step++) {
            int action = random.nextInt(256);
            int left = (action >>> 4) & 3;
            int right = action & 3;
            int kind = (action >>> 2) & 3;
            String u = nodes[left], v = nodes[right];
            if (kind <= 1) {
                graph.addEdge(u, v, weights[random.nextInt(weights.length)]);
            } else if (kind == 2 && graph.hasEdge(u, v)) {
                graph.removeEdge(u, v);
            } else {
                List<String> beforeNodes = graph.nodes();
                int beforeEdgeCount = graph.edges().size();
                expectThrown(() -> graph.addEdge("invalid", "sentinel", Double.NaN))
                        .toThrow(IllegalArgumentException.class);
                expect(graph.nodes()).toEqual(beforeNodes);
                expect(graph.edges().size()).toBe(beforeEdgeCount);
            }
            for (String start : nodes) {
                for (String end : nodes) {
                    ShortestPathResult actual = ShortestPaths.shortestPath(graph, start, end);
                    OracleResult expected = oracle(graph, start, end, new HashSet<>(List.of(start)), 0.0);
                    expect(actual.status()).toBe(expected.status());
                    if (expected.status() == ShortestPathResult.Status.FINITE) {
                        expect(actual.distance().getAsDouble()).toBe(expected.distance());
                        expect(actual.path().get(0)).toBe(start);
                        expect(actual.path().get(actual.path().size() - 1)).toBe(end);
                    }
                }
            }
        }
    }


    private static void minimumSpanningForestResultEnforcesFiniteSumInvariant() {
        var finite = new MinimumSpanningForestResult(List.of(), 0,
                MinimumSpanningForestResult.SumStatus.FINITE, java.util.OptionalDouble.of(Double.MAX_VALUE));
        expect(finite.totalWeight().getAsDouble()).toBe(Double.MAX_VALUE);
        double[] nonFinite = {Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY};
        for (double value : nonFinite) {
            expectThrown(() -> new MinimumSpanningForestResult(List.of(), 0,
                    MinimumSpanningForestResult.SumStatus.FINITE, java.util.OptionalDouble.of(value)))
                    .toThrow(IllegalArgumentException.class);
        }
        expectThrown(() -> new MinimumSpanningForestResult(List.of(), 0,
                MinimumSpanningForestResult.SumStatus.FINITE, java.util.OptionalDouble.empty()))
                .toThrow(IllegalArgumentException.class);
        expectThrown(() -> new MinimumSpanningForestResult(List.of(), 0,
                MinimumSpanningForestResult.SumStatus.OVERFLOW, java.util.OptionalDouble.of(1.0)))
                .toThrow(IllegalArgumentException.class);
        var overflow = new MinimumSpanningForestResult(List.of(), 0,
                MinimumSpanningForestResult.SumStatus.OVERFLOW, java.util.OptionalDouble.empty());
        expect(overflow.totalWeight().isPresent()).toBeFalse();
    }

    private static void minimumSpanningForestBoundariesAndDeterminism() {
        Graph empty = new Graph();
        expect(MinimumSpanningForest.compute(empty).componentCount()).toBe(0);
        expect(MinimumSpanningForest.compute(empty).edges()).toEqual(List.of());
        Graph isolated = new Graph();
        isolated.addNode("alone");
        var one = MinimumSpanningForest.compute(isolated);
        expect(one.componentCount()).toBe(1);
        expect(one.edges()).toEqual(List.of());
        expect(one.totalWeight().getAsDouble()).toBe(0.0);

        Graph graph = new Graph();
        graph.addEdge("c", "c", 0.0);
        graph.addEdge("z", "a", 1.0);
        graph.addEdge("b", "z", 1.0);
        graph.addEdge("a", "b", 1.0);
        graph.addNode("island");
        var forest = MinimumSpanningForest.compute(graph);
        expect(edgeSignatures(forest.edges())).toEqual(List.of("a|b|1.0", "a|z|1.0"));
        expect(forest.componentCount()).toBe(3);
        expect(forest.edges().size()).toBe(graph.size() - forest.componentCount());
        boolean immutable = false;
        try { forest.edges().clear(); } catch (UnsupportedOperationException expected) { immutable = true; }
        expect(immutable).toBeTrue();

        Graph reverse = new Graph();
        reverse.addEdge("a", "b", 1.0);
        reverse.addEdge("a", "z", 1.0);
        reverse.addEdge("b", "z", 1.0);
        reverse.addEdge("c", "c", 0.0);
        reverse.addNode("island");
        expect(edgeSignatures(MinimumSpanningForest.compute(reverse).edges())).toEqual(edgeSignatures(forest.edges()));

        Graph max = new Graph();
        max.addEdge("a", "b", Double.MAX_VALUE);
        var maximum = MinimumSpanningForest.compute(max);
        expect(maximum.sumStatus()).toBe(MinimumSpanningForestResult.SumStatus.FINITE);
        expect(maximum.totalWeight().getAsDouble()).toBe(Double.MAX_VALUE);
        max.addEdge("b", "c", Double.MAX_VALUE);
        var overflow = MinimumSpanningForest.compute(max);
        expect(overflow.sumStatus()).toBe(MinimumSpanningForestResult.SumStatus.OVERFLOW);
        expect(overflow.totalWeight().isPresent()).toBeFalse();
        expect(overflow.edges().size()).toBe(2);
    }

    private static void minimumSpanningForestMatchesExhaustiveOracle() {
        String[] nodes = {"a", "b", "c", "d"};
        int[][] pairs = {{0,1},{0,2},{0,3},{1,2},{1,3},{2,3}};
        // Every one of 4^6 simple graphs (absent or weights 0, 1, 2) is
        // checked against all edge subsets, an independent spanning-forest oracle.
        int configurations = 1;
        for (int i = 0; i < pairs.length; i++) configurations *= 4;
        for (int code = 0; code < configurations; code++) {
            Graph graph = new Graph();
            for (String node : nodes) graph.addNode(node);
            int value = code;
            for (int[] pair : pairs) {
                int digit = value & 3;
                value >>>= 2;
                if (digit != 0) graph.addEdge(nodes[pair[0]], nodes[pair[1]], digit - 1.0);
            }
            var actual = MinimumSpanningForest.compute(graph);
            OracleForest expected = exhaustiveForest(graph, nodes);
            expect(actual.componentCount()).toBe(expected.components());
            expect(actual.totalWeight().getAsDouble()).toBe(expected.weight());
            expect(actual.edges().size()).toBe(nodes.length - expected.components());
        }
        Graph negativeControl = new Graph();
        negativeControl.addEdge("a", "b", 1.0);
        negativeControl.addEdge("b", "c", 2.0);
        negativeControl.addEdge("a", "c", 9.0);
        OracleForest optimum = exhaustiveForest(negativeControl, new String[] {"a", "b", "c"});
        // This candidate is a valid spanning tree, but its heavier edge must make
        // the independent validator reject it as non-minimal.
        List<Graph.WeightedEdge> nonMinimal = List.of(
                new Graph.WeightedEdge("a", "b", 1.0), new Graph.WeightedEdge("a", "c", 9.0));
        expect(candidateMatchesOracle(negativeControl, new String[] {"a", "b", "c"}, nonMinimal)).toBeFalse();
        expect(optimum.weight()).toBe(3.0);
    }

    private static List<String> edgeSignatures(List<Graph.WeightedEdge> edges) {
        return edges.stream().map(edge -> edge.leftNode() + "|" + edge.rightNode() + "|" + edge.weight()).toList();
    }

    private record OracleForest(int components, double weight) {}

    private static OracleForest exhaustiveForest(Graph graph, String[] nodes) {
        List<Graph.WeightedEdge> edges = graph.edges();
        int bestComponents = -1;
        double bestWeight = Double.POSITIVE_INFINITY;
        int masks = 1 << edges.size();
        for (int mask = 0; mask < masks; mask++) {
            int[] parent = new int[nodes.length];
            for (int i = 0; i < parent.length; i++) parent[i] = i;
            int count = nodes.length;
            double weight = 0.0;
            boolean acyclic = true;
            for (int i = 0; i < edges.size(); i++) if ((mask & (1 << i)) != 0) {
                Graph.WeightedEdge edge = edges.get(i);
                int left = findIndex(parent, List.of(nodes).indexOf(edge.leftNode()));
                int right = findIndex(parent, List.of(nodes).indexOf(edge.rightNode()));
                if (left == right) { acyclic = false; break; }
                parent[left] = right;
                count--;
                weight += edge.weight();
            }
            if (!acyclic) continue;
            boolean spansGraphComponents = true;
            for (Graph.WeightedEdge edge : edges) {
                int left = findIndex(parent, List.of(nodes).indexOf(edge.leftNode()));
                int right = findIndex(parent, List.of(nodes).indexOf(edge.rightNode()));
                if (left != right) { spansGraphComponents = false; break; }
            }
            if (spansGraphComponents && (bestComponents < 0 || count < bestComponents
                    || (count == bestComponents && weight < bestWeight))) {
                bestComponents = count;
                bestWeight = weight;
            }
        }
        return new OracleForest(bestComponents, bestWeight);
    }

    private static boolean candidateMatchesOracle(Graph graph, String[] nodes, List<Graph.WeightedEdge> candidate) {
        int[] parent = new int[nodes.length];
        for (int i = 0; i < parent.length; i++) parent[i] = i;
        double total = 0.0;
        for (Graph.WeightedEdge selected : candidate) {
            if (!graph.hasEdge(selected.leftNode(), selected.rightNode())
                    || graph.edgeWeight(selected.leftNode(), selected.rightNode()) != selected.weight()) return false;
            int leftIndex = List.of(nodes).indexOf(selected.leftNode());
            int rightIndex = List.of(nodes).indexOf(selected.rightNode());
            if (leftIndex < 0 || rightIndex < 0) return false;
            int left = findIndex(parent, leftIndex), right = findIndex(parent, rightIndex);
            if (left == right) return false;
            parent[left] = right;
            total += selected.weight();
        }
        for (Graph.WeightedEdge edge : graph.edges()) {
            if (findIndex(parent, List.of(nodes).indexOf(edge.leftNode()))
                    != findIndex(parent, List.of(nodes).indexOf(edge.rightNode()))) return false;
        }
        OracleForest optimum = exhaustiveForest(graph, nodes);
        return candidate.size() == nodes.length - optimum.components() && total == optimum.weight();
    }

    private static int findIndex(int[] parent, int item) {
        while (parent[item] != item) item = parent[item];
        return item;
    }

    private static void minimumSpanningForestSeededHistories() {
        String[] nodes = {"a", "b", "c", "d", "e"};
        double[] weights = {0.0, 1.0, 3.0, Double.MAX_VALUE};
        Random random = new Random(0x4d534648495354L);
        Graph graph = new Graph();
        for (String node : nodes) graph.addNode(node);
        for (int step = 0; step < 160; step++) {
            String left = nodes[random.nextInt(nodes.length)];
            String right = nodes[random.nextInt(nodes.length)];
            int action = random.nextInt(4);
            if (action < 2) graph.addEdge(left, right, weights[random.nextInt(weights.length)]);
            else if (action == 2 && graph.hasEdge(left, right)) graph.removeEdge(left, right);
            else {
                List<String> beforeNodes = graph.nodes();
                int beforeEdges = graph.edges().size();
                expectThrown(() -> graph.addEdge("bad-left", "bad-right", Double.NaN))
                        .toThrow(IllegalArgumentException.class);
                expect(graph.nodes()).toEqual(beforeNodes);
                expect(graph.edges().size()).toBe(beforeEdges);
            }
            var result = MinimumSpanningForest.compute(graph);
            OracleForest expected = exhaustiveForest(graph, nodes);
            expect(result.componentCount()).toBe(expected.components());
            expect(result.edges().size()).toBe(graph.size() - result.componentCount());
            expect(result.edges().stream().noneMatch(e -> e.leftNode().equals(e.rightNode()))).toBeTrue();
            expect(result.sumStatus()).toBe(Double.isFinite(expected.weight())
                    ? MinimumSpanningForestResult.SumStatus.FINITE
                    : MinimumSpanningForestResult.SumStatus.OVERFLOW);
            if (Double.isFinite(expected.weight())) expect(result.totalWeight().getAsDouble()).toBe(expected.weight());
            expect(edgeSignatures(result.edges())).toEqual(edgeSignatures(MinimumSpanningForest.compute(graph).edges()));
        }
    }

    private record OracleResult(ShortestPathResult.Status status, double distance) {}

    private static OracleResult oracle(Graph graph, String current, String end, Set<String> seen, double sum) {
        if (current.equals(end)) return new OracleResult(ShortestPathResult.Status.FINITE, sum);
        boolean connectedOverflow = false;
        boolean finite = false;
        double best = Double.POSITIVE_INFINITY;
        for (String neighbor : graph.neighbors(current)) {
            if (seen.contains(neighbor)) continue;
            double next = sum + graph.edgeWeight(current, neighbor);
            if (!Double.isFinite(next)) {
                if (topologicallyReaches(graph, neighbor, end)) connectedOverflow = true;
                continue;
            }
            seen.add(neighbor);
            OracleResult route = oracle(graph, neighbor, end, seen, next);
            seen.remove(neighbor);
            if (route.status() == ShortestPathResult.Status.FINITE) {
                finite = true;
                best = Math.min(best, route.distance());
            } else if (route.status() == ShortestPathResult.Status.OVERFLOW) {
                connectedOverflow = true;
            }
        }
        if (finite) return new OracleResult(ShortestPathResult.Status.FINITE, best);
        return new OracleResult(connectedOverflow ? ShortestPathResult.Status.OVERFLOW
                : ShortestPathResult.Status.DISCONNECTED, 0.0);
    }

    private static boolean topologicallyReaches(Graph graph, String start, String end) {
        return Traversals.breadthFirst(graph, start).contains(end);
    }
}
