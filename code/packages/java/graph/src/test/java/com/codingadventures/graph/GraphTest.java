package com.codingadventures.graph;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.SplittableRandom;

public final class GraphTest {

    private static final List<String> EDGE_LABELS = List.of("", "\0", "a", "a\0b", "b\0c", "c");

    private GraphTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        test(suite, "undirectedEdgesAreSymmetric", GraphTest::undirectedEdgesAreSymmetric);
        test(suite, "traversalsUseSharedHelpers", GraphTest::traversalsUseSharedHelpers);
        test(suite, "connectedComponentsSplitDisconnectedSubgraphs", GraphTest::connectedComponentsSplitDisconnectedSubgraphs);
        test(suite, "removingMissingNodeThrows", GraphTest::removingMissingNodeThrows);
        test(suite, "propertyBagsTrackGraphNodeAndEdgeMetadata", GraphTest::propertyBagsTrackGraphNodeAndEdgeMetadata);
        test(suite, "delimiterCollisionKeepsBothInsertionOrdersIndependent", GraphTest::delimiterCollisionKeepsBothInsertionOrdersIndependent);
        test(suite, "nulSelfLoopAndEmptyLabelRemainDistinct", GraphTest::nulSelfLoopAndEmptyLabelRemainDistinct);
        test(suite, "finiteEdgePairEnumerationMatchesNestedMapModel", GraphTest::finiteEdgePairEnumerationMatchesNestedMapModel);
        test(suite, "seededEdgePairHistoriesMatchNestedMapModel", GraphTest::seededEdgePairHistoriesMatchNestedMapModel);
        test(suite, "oldDelimiterIdentityNegativeControlIsRejected", GraphTest::oldDelimiterIdentityNegativeControlIsRejected);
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
                    } catch (AssertionError e) {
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

    private static void delimiterCollisionKeepsBothInsertionOrdersIndependent() {
        for (boolean secondFirst : List.of(false, true)) {
            Graph graph = new Graph();
            if (secondFirst) {
                graph.addEdge("a\0b", "c", 3.0, Map.of("tag", "second"));
                graph.addEdge("a", "b\0c", 2.0, Map.of("tag", "first"));
            } else {
                graph.addEdge("a", "b\0c", 2.0, Map.of("tag", "first"));
                graph.addEdge("a\0b", "c", 3.0, Map.of("tag", "second"));
            }
            expect(graph.edges().size()).toBe(2);
            assertEdge(graph, "a", "b\0c", 2.0, "first");
            assertEdge(graph, "a\0b", "c", 3.0, "second");

            graph.setEdgeProperty("b\0c", "a", "tag", "first-updated");
            graph.setEdgeProperty("c", "a\0b", "weight", 4.0);
            assertEdge(graph, "a", "b\0c", 2.0, "first-updated");
            assertEdge(graph, "a\0b", "c", 4.0, "second");

            graph.removeEdge("b\0c", "a");
            expect(graph.hasEdge("a", "b\0c")).toBeFalse();
            assertEdge(graph, "a\0b", "c", 4.0, "second");
            graph.addEdge("a", "b\0c", 5.0, Map.of("tag", "restored"));
            graph.removeNode("a\0b");
            expect(graph.hasEdge("a\0b", "c")).toBeFalse();
            assertEdge(graph, "a", "b\0c", 5.0, "restored");
            expect(graph.edges().size()).toBe(1);
        }
    }

    private static void nulSelfLoopAndEmptyLabelRemainDistinct() {
        Graph graph = new Graph();
        graph.addEdge("\0loop", "\0loop", 6.0, Map.of("tag", "self"));
        graph.addEdge("", "\0loop", 2.0, Map.of("tag", "empty"));
        assertEdge(graph, "\0loop", "\0loop", 6.0, "self");
        assertEdge(graph, "", "\0loop", 2.0, "empty");
        expect(graph.edges().size()).toBe(2);
        graph.removeEdge("\0loop", "\0loop");
        assertEdge(graph, "", "\0loop", 2.0, "empty");
        graph.addEdge("\0loop", "\0loop", 7.0, Map.of("tag", "again"));
        graph.removeNode("\0loop");
        expect(graph.edges().size()).toBe(0);
        expect(graph.hasNode("")).toBeTrue();
    }

    private static void finiteEdgePairEnumerationMatchesNestedMapModel() {
        Graph graph = new Graph();
        EdgeModel model = new EdgeModel();
        List<String[]> pairs = new ArrayList<>();
        for (int left = 0; left < EDGE_LABELS.size(); left++) {
            for (int right = left; right < EDGE_LABELS.size(); right++) {
                pairs.add(new String[] {EDGE_LABELS.get(left), EDGE_LABELS.get(right)});
            }
        }
        for (int index = pairs.size() - 1; index >= 0; index--) {
            String[] pair = pairs.get(index);
            double weight = index + 0.25;
            String tag = "pair-" + index;
            graph.addEdge(pair[1], pair[0], weight, Map.of("tag", tag));
            model.put(pair[0], pair[1], new ExpectedEdge(weight, tag));
            assertModel(graph, model, "enumerate insert " + index);
        }
        for (int index = 0; index < pairs.size(); index += 2) {
            String[] pair = pairs.get(index);
            graph.removeEdge(pair[0], pair[1]);
            model.remove(pair[0], pair[1]);
            assertModel(graph, model, "enumerate remove " + index);
        }
    }

    private static void seededEdgePairHistoriesMatchNestedMapModel() {
        String replay = System.getenv("GRAPH_EDGE_REPLAY_SEED");
        int histories = replay == null ? 256 : 1;
        for (int history = 0; history < histories; history++) {
            long seed = replay == null ? 0x5eedbeefL + history : Long.decode(replay);
            Graph graph = new Graph();
            EdgeModel model = new EdgeModel();
            SplittableRandom random = new SplittableRandom(seed);
            for (int step = 0; step < 64; step++) {
                String left = EDGE_LABELS.get(random.nextInt(EDGE_LABELS.size()));
                String right = EDGE_LABELS.get(random.nextInt(EDGE_LABELS.size()));
                ExpectedEdge current = model.get(left, right);
                int operation = random.nextInt(5);
                try {
                    if (operation == 0 || current == null) {
                        double weight = step + 0.25;
                        String tag = "seed-" + seed + "-step-" + step;
                        graph.addEdge(left, right, weight, Map.of("tag", tag));
                        model.put(left, right, new ExpectedEdge(weight, tag));
                    } else if (operation == 1) {
                        graph.removeEdge(right, left);
                        model.remove(left, right);
                    } else if (operation == 2) {
                        String tag = "changed-" + step;
                        graph.setEdgeProperty(right, left, "tag", tag);
                        model.put(left, right, new ExpectedEdge(current.weight(), tag));
                    } else if (operation == 3) {
                        graph.removeEdgeProperty(left, right, "tag");
                        model.put(left, right, new ExpectedEdge(current.weight(), null));
                    } else {
                        double weight = step + 0.5;
                        graph.setEdgeProperty(left, right, "weight", weight);
                        model.put(left, right, new ExpectedEdge(weight, current.tag()));
                    }
                    assertModel(graph, model, "seed=" + seed + " step=" + step);
                } catch (RuntimeException | AssertionError failure) {
                    throw new AssertionError("edge pair replay: seed=" + seed + " step=" + step
                            + " operation=" + operation, failure);
                }
            }
        }
    }

    private static void oldDelimiterIdentityNegativeControlIsRejected() {
        String first = oldDelimiterKey("a", "b\0c");
        String second = oldDelimiterKey("a\0b", "c");
        Map<String, String> faultyProperties = new LinkedHashMap<>();
        faultyProperties.put(first, "first");
        faultyProperties.put(second, "second");
        require(faultyProperties.size() == 1, "old delimiter identity must lose one pair");
        require("second".equals(faultyProperties.get(first)), "old delimiter identity must alias properties");

        EdgeModel model = new EdgeModel();
        model.put("a", "b\0c", new ExpectedEdge(2.0, "first"));
        model.put("a\0b", "c", new ExpectedEdge(3.0, "second"));
        require(model.size() == 2, "nested pair model must retain both pairs");
        Graph graph = new Graph();
        graph.addEdge("a", "b\0c", 2.0, Map.of("tag", "first"));
        graph.addEdge("a\0b", "c", 3.0, Map.of("tag", "second"));
        assertModel(graph, model, "old delimiter negative control");
    }

    private static String oldDelimiterKey(String left, String right) {
        return left.compareTo(right) <= 0 ? left + "\0" + right : right + "\0" + left;
    }

    private static void assertEdge(Graph graph, String left, String right, double weight, String tag) {
        expect(graph.hasEdge(left, right)).toBeTrue();
        expect(graph.hasEdge(right, left)).toBeTrue();
        expect(graph.edgeWeight(left, right)).toBe(weight);
        expect(graph.edgeWeight(right, left)).toBe(weight);
        Map<String, Object> properties = graph.edgeProperties(right, left);
        expect(properties.get("weight")).toBe(weight);
        if (tag == null) {
            expect(properties.containsKey("tag")).toBeFalse();
        } else {
            expect(properties.get("tag")).toBe(tag);
        }
    }

    private static void assertModel(Graph graph, EdgeModel model, String context) {
        Map<String, Map<String, Double>> actual = new LinkedHashMap<>();
        int edgeCount = 0;
        for (Graph.WeightedEdge edge : graph.edges()) {
            require(edge.leftNode().compareTo(edge.rightNode()) <= 0, context + ": noncanonical edge");
            Map<String, Double> rightNodes = actual.computeIfAbsent(edge.leftNode(), ignored -> new LinkedHashMap<>());
            require(rightNodes.putIfAbsent(edge.rightNode(), edge.weight()) == null, context + ": duplicate edge");
            edgeCount++;
        }
        require(edgeCount == model.size(), context + ": wrong edge count");
        require(actual.equals(model.weights()), context + ": wrong edge pairs or weights");
        for (String left : EDGE_LABELS) {
            for (String right : EDGE_LABELS) {
                ExpectedEdge expected = model.get(left, right);
                require(graph.hasEdge(left, right) == (expected != null), context + ": wrong membership");
                if (expected != null) {
                    assertEdge(graph, left, right, expected.weight(), expected.tag());
                }
            }
        }
    }

    private static void require(boolean condition, String message) {
        if (!condition) {
            throw new AssertionError(message);
        }
    }

    private record ExpectedEdge(double weight, String tag) {}

    private static final class EdgeModel {
        private final Map<String, Map<String, ExpectedEdge>> pairs = new LinkedHashMap<>();

        private ExpectedEdge get(String left, String right) {
            String first = left.compareTo(right) <= 0 ? left : right;
            String second = left.compareTo(right) <= 0 ? right : left;
            return pairs.getOrDefault(first, Map.of()).get(second);
        }

        private void put(String left, String right, ExpectedEdge edge) {
            String first = left.compareTo(right) <= 0 ? left : right;
            String second = left.compareTo(right) <= 0 ? right : left;
            pairs.computeIfAbsent(first, ignored -> new LinkedHashMap<>()).put(second, edge);
        }

        private void remove(String left, String right) {
            String first = left.compareTo(right) <= 0 ? left : right;
            String second = left.compareTo(right) <= 0 ? right : left;
            Map<String, ExpectedEdge> rightNodes = pairs.get(first);
            if (rightNodes != null) {
                rightNodes.remove(second);
                if (rightNodes.isEmpty()) {
                    pairs.remove(first);
                }
            }
        }

        private int size() {
            return pairs.values().stream().mapToInt(Map::size).sum();
        }

        private Map<String, Map<String, Double>> weights() {
            Map<String, Map<String, Double>> result = new LinkedHashMap<>();
            for (Map.Entry<String, Map<String, ExpectedEdge>> row : pairs.entrySet()) {
                Map<String, Double> rightNodes = new LinkedHashMap<>();
                for (Map.Entry<String, ExpectedEdge> edge : row.getValue().entrySet()) {
                    rightNodes.put(edge.getKey(), edge.getValue().weight());
                }
                result.put(row.getKey(), rightNodes);
            }
            return result;
        }
    }
}
