package com.codingadventures.graph;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.List;
import java.util.Map;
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
        test(suite, "nulInNodeNamesDoesNotAliasEdgeProperties", GraphTest::nulInNodeNamesDoesNotAliasEdgeProperties);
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
}
