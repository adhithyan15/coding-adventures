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
import java.util.LinkedHashSet;
import java.util.List;
import java.util.NoSuchElementException;
import java.util.Random;
import java.util.Set;

public final class TraversalIteratorTest {
    private TraversalIteratorTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        TraversalIteratorTest tests = new TraversalIteratorTest();
        test(suite, "factoriesValidateImmediatelyAndIteratorsAreIndependent", tests::factoriesValidateImmediatelyAndIteratorsAreIndependent);
        test(suite, "hasNextAndNextDeferNeighborReadsUntilAfterReturningStart", tests::hasNextAndNextDeferNeighborReadsUntilAfterReturningStart);
        test(suite, "nextWithoutHasNextAndEarlyStopDoNotExpand", tests::nextWithoutHasNextAndEarlyStopDoNotExpand);
        test(suite, "candidateRemovedBetweenHasNextAndNextIsSkipped", tests::candidateRemovedBetweenHasNextAndNextIsSkipped);
        test(suite, "removedCurrentNodeIsNotExpandedAndRemovedStartIsEmpty", tests::removedCurrentNodeIsNotExpandedAndRemovedStartIsEmpty);
        test(suite, "stableTraversalOrderMatchesEagerMethodsWithCyclesAndSelfLoops", tests::stableTraversalOrderMatchesEagerMethodsWithCyclesAndSelfLoops);
        test(suite, "exhaustiveSmallGraphsMatchIndependentOrderedEdgeModel", tests::exhaustiveSmallGraphsMatchIndependentOrderedEdgeModel);
        test(suite, "deterministicByteHistoriesMatchIndependentModel", tests::deterministicByteHistoriesMatchIndependentModel);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try { body.run(); return Verdict.PASS; }
            catch (BootstrapAssertionError e) { return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage()); }
            catch (RuntimeException | Error e) { throw e; }
            catch (Throwable t) { throw new AssertionError(t); }
        });
    }

    private static void assertEquals(Object expected, Object actual) { expect(actual).toEqual(expected); }
    private static void assertEquals(Object expected, Object actual, String message) {
        try {
            expect(actual).toEqual(expected);
        } catch (BootstrapAssertionError e) {
            throw new BootstrapAssertionError(message + ": " + e.getMessage());
        }
    }
    private static void assertEquals(int expected, int actual) { expect(actual).toBe(expected); }
    private static void assertTrue(boolean actual) { expect(actual).toBeTrue(); }
    private static void assertFalse(boolean actual) { expect(actual).toBeFalse(); }
    private static void assertThrows(Class<? extends Throwable> type, ThrowingRunnable body) {
        expectThrown(body::run).toThrow(type);
    }
    @FunctionalInterface private interface ThrowingRunnable { void run() throws Throwable; }

    void factoriesValidateImmediatelyAndIteratorsAreIndependent() {
        Graph graph = new Graph();
        assertThrows(NodeNotFoundError.class, () -> Traversals.breadthFirstIterator(graph, "missing"));
        assertThrows(NodeNotFoundError.class, () -> Traversals.depthFirstIterator(graph, "missing"));

        graph.addEdge("A", "B");
        var bfsFirst = Traversals.breadthFirstIterator(graph, "A");
        var bfsSecond = Traversals.breadthFirstIterator(graph, "A");
        assertEquals(List.of("A", "B"), drain(bfsFirst));
        assertEquals(List.of("A", "B"), drain(bfsSecond));

        var dfsFirst = Traversals.depthFirstIterator(graph, "A");
        var dfsSecond = Traversals.depthFirstIterator(graph, "A");
        assertEquals(List.of("A", "B"), drain(dfsFirst));
        assertEquals(List.of("A", "B"), drain(dfsSecond));
    }

    void hasNextAndNextDeferNeighborReadsUntilAfterReturningStart() {
        CountingGraph graph = new CountingGraph();
        graph.addEdge("A", "B");
        var bfs = Traversals.breadthFirstIterator(graph, "A");
        assertEquals(0, graph.neighborReads);
        assertTrue(bfs.hasNext());
        assertTrue(bfs.hasNext());
        assertEquals(0, graph.neighborReads);
        assertEquals("A", bfs.next());
        assertEquals(0, graph.neighborReads);

        graph.addEdge("A", "C");
        assertTrue(bfs.hasNext());
        assertEquals(1, graph.neighborReads);
        assertTrue(bfs.hasNext());
        assertEquals(1, graph.neighborReads);
        graph.addEdge("A", "D");
        assertEquals("B", bfs.next());
        assertEquals("C", bfs.next());
        assertFalse(bfs.hasNext());
        assertThrows(NoSuchElementException.class, bfs::next);

        CountingGraph dfsGraph = new CountingGraph();
        dfsGraph.addEdge("A", "B");
        var dfs = Traversals.depthFirstIterator(dfsGraph, "A");
        assertEquals("A", dfs.next());
        dfsGraph.addEdge("A", "C");
        assertTrue(dfs.hasNext()); // sees C because expansion has not happened yet
        assertTrue(dfs.hasNext());
        dfsGraph.addEdge("A", "D"); // too late: A's neighbors are already cached
        assertEquals("B", dfs.next());
        assertEquals("C", dfs.next());
        assertFalse(dfs.hasNext());
    }

    void nextWithoutHasNextAndEarlyStopDoNotExpand() {
        CountingGraph graph = new CountingGraph();
        graph.addEdge("A", "B");
        var bfs = Traversals.breadthFirstIterator(graph, "A");
        assertEquals("A", bfs.next());
        assertEquals(0, graph.neighborReads);

        var dfs = Traversals.depthFirstIterator(graph, "A");
        assertEquals("A", dfs.next());
        assertEquals(0, graph.neighborReads);
    }

    void candidateRemovedBetweenHasNextAndNextIsSkipped() {
        CountingGraph graph = new CountingGraph();
        graph.addEdge("A", "B");
        graph.addEdge("A", "C");
        var bfs = Traversals.breadthFirstIterator(graph, "A");
        assertEquals("A", bfs.next());
        assertTrue(bfs.hasNext()); // expands A and caches B
        graph.removeNode("B");
        assertEquals("C", bfs.next());
        assertFalse(bfs.hasNext());

        CountingGraph dfsGraph = new CountingGraph();
        dfsGraph.addEdge("A", "B");
        dfsGraph.addEdge("A", "C");
        var dfs = Traversals.depthFirstIterator(dfsGraph, "A");
        assertEquals("A", dfs.next());
        assertTrue(dfs.hasNext()); // expands A and caches B
        dfsGraph.removeNode("B");
        assertEquals("C", dfs.next());
        assertFalse(dfs.hasNext());
    }

    void removedCurrentNodeIsNotExpandedAndRemovedStartIsEmpty() {
        CountingGraph graph = new CountingGraph();
        graph.addEdge("A", "B");
        var bfs = Traversals.breadthFirstIterator(graph, "A");
        assertEquals("A", bfs.next());
        graph.removeNode("A");
        assertFalse(bfs.hasNext());
        assertEquals(0, graph.neighborReads);

        CountingGraph removedBeforeFirstNext = new CountingGraph();
        removedBeforeFirstNext.addEdge("A", "B");
        var pendingStart = Traversals.breadthFirstIterator(removedBeforeFirstNext, "A");
        removedBeforeFirstNext.removeNode("A");
        assertFalse(pendingStart.hasNext());

        Graph dfsGraph = new Graph();
        dfsGraph.addEdge("A", "B");
        var dfs = Traversals.depthFirstIterator(dfsGraph, "A");
        assertEquals("A", dfs.next());
        dfsGraph.removeNode("A");
        assertFalse(dfs.hasNext());
    }

    void stableTraversalOrderMatchesEagerMethodsWithCyclesAndSelfLoops() {
        Graph graph = new Graph();
        graph.addEdge("A", "B");
        graph.addEdge("A", "D");
        graph.addEdge("B", "C");
        graph.addEdge("A", "A");
        graph.addEdge("C", "A");

        assertEquals(graph.breadthFirst("A"), drain(Traversals.breadthFirstIterator(graph, "A")));
        assertEquals(graph.depthFirst("A"), drain(Traversals.depthFirstIterator(graph, "A")));
        assertEquals(List.of("A", "B", "D", "C"), graph.breadthFirst("A"));
        assertEquals(List.of("A", "B", "C", "D"), graph.depthFirst("A"));

        CountingGraph alternateRepresentation = new CountingGraph();
        alternateRepresentation.addEdge("A", "B");
        alternateRepresentation.addEdge("A", "D");
        alternateRepresentation.addEdge("B", "C");
        alternateRepresentation.addEdge("A", "A");
        alternateRepresentation.addEdge("C", "A");
        assertEquals(Traversals.breadthFirst(alternateRepresentation, "A"),
                drain(Traversals.breadthFirstIterator(alternateRepresentation, "A")));
        assertEquals(Traversals.depthFirst(alternateRepresentation, "A"),
                drain(Traversals.depthFirstIterator(alternateRepresentation, "A")));
        assertEquals(List.of("A", "B", "D", "C"), Traversals.breadthFirst(alternateRepresentation, "A"));
        assertEquals(List.of("A", "B", "C", "D"), Traversals.depthFirst(alternateRepresentation, "A"));
    }

    void exhaustiveSmallGraphsMatchIndependentOrderedEdgeModel() {
        int topologyCount = 0;
        int rootCount = 0;
        int observations = 0;

        for (int nodeCount = 0; nodeCount <= 3; nodeCount++) {
            List<String> labels = new ArrayList<>();
            for (int i = 0; i < nodeCount; i++) labels.add("n" + i);
            List<Edge> possible = possibleEdges(labels);
            int limit = 1 << possible.size();
            for (int mask = 0; mask < limit; mask++) {
                topologyCount++;
                List<Edge> edges = new ArrayList<>();
                for (int bit = 0; bit < possible.size(); bit++) {
                    if ((mask & (1 << bit)) != 0) edges.add(possible.get(bit));
                }
                Model model = new Model(labels, edges);
                Graph graph = new Graph();
                labels.forEach(graph::addNode);
                edges.forEach(edge -> graph.addEdge(edge.left(), edge.right()));
                for (String root : labels) {
                    rootCount++;
                    assertEquals(model.bfs(root), drain(Traversals.breadthFirstIterator(graph, root)));
                    observations++;
                    assertEquals(model.dfs(root), drain(Traversals.depthFirstIterator(graph, root)));
                    observations++;
                }
            }
        }

        assertEquals(75, topologyCount);
        assertEquals(210, rootCount);
        assertEquals(420, observations);
    }

    void deterministicByteHistoriesMatchIndependentModel() {
        int transitions = 0;
        for (int seed = 0; seed < 12; seed++) {
            Graph graph = new Graph();
            Model model = new Model(List.of(), List.of());
            Random random = new Random(seed * 0x9e3779b9L + 0x51L);

            for (int step = 0; step < 24; step++) {
                int value = random.nextInt(256);
                String left = "n" + ((value >>> 2) % 6);
                String right = "n" + ((value >>> 5) % 6);
                switch (value & 3) {
                    case 0 -> { graph.addNode(left); model.addNode(left); }
                    case 1 -> { graph.addEdge(left, right); model.addEdge(left, right); }
                    case 2 -> {
                        if (model.hasEdge(left, right)) {
                            graph.removeEdge(left, right);
                            model.removeEdge(left, right);
                        } else {
                            assertThrows(EdgeNotFoundError.class, () -> graph.removeEdge(left, right));
                        }
                    }
                    case 3 -> {
                        if (model.hasNode(left)) {
                            graph.removeNode(left);
                            model.removeNode(left);
                        } else {
                            assertThrows(NodeNotFoundError.class, () -> graph.removeNode(left));
                        }
                    }
                }

                assertEquals(model.nodes(), graph.nodes(), diagnostic(seed, step, value, "nodes"));
                for (String root : model.nodes()) {
                    assertEquals(model.bfs(root), drain(Traversals.breadthFirstIterator(graph, root)),
                            diagnostic(seed, step, value, "BFS " + root));
                    assertEquals(model.dfs(root), drain(Traversals.depthFirstIterator(graph, root)),
                            diagnostic(seed, step, value, "DFS " + root));
                }
                transitions++;
            }
        }
        assertEquals(288, transitions);
    }

    private static String diagnostic(int seed, int step, int value, String query) {
        return "seed=" + seed + " step=" + step + " byte=" + Integer.toHexString(value) + " query=" + query;
    }

    private static List<String> drain(java.util.Iterator<String> iterator) {
        List<String> result = new ArrayList<>();
        iterator.forEachRemaining(result::add);
        return result;
    }

    private static List<Edge> possibleEdges(List<String> labels) {
        List<Edge> result = new ArrayList<>();
        for (int i = 0; i < labels.size(); i++) {
            for (int j = i; j < labels.size(); j++) result.add(new Edge(labels.get(i), labels.get(j)));
        }
        return result;
    }

    private record Edge(String left, String right) {}

    private static final class Model {
        private final LinkedHashSet<String> nodes = new LinkedHashSet<>();
        private final LinkedHashSet<Edge> edges = new LinkedHashSet<>();

        Model(List<String> initialNodes, List<Edge> initialEdges) {
            nodes.addAll(initialNodes);
            for (Edge edge : initialEdges) addEdge(edge.left(), edge.right());
        }

        List<String> nodes() { return List.copyOf(nodes); }
        boolean hasNode(String node) { return nodes.contains(node); }
        boolean hasEdge(String left, String right) { return edges.contains(canonical(left, right)); }
        void addNode(String node) { nodes.add(node); }
        void addEdge(String left, String right) {
            addNode(left);
            addNode(right);
            edges.add(canonical(left, right));
        }
        void removeEdge(String left, String right) { edges.remove(canonical(left, right)); }
        void removeNode(String node) {
            nodes.remove(node);
            edges.removeIf(edge -> edge.left().equals(node) || edge.right().equals(node));
        }

        List<String> neighbors(String node) {
            LinkedHashSet<String> result = new LinkedHashSet<>();
            for (Edge edge : edges) {
                if (edge.left().equals(node)) result.add(edge.right());
                if (edge.right().equals(node)) result.add(edge.left());
            }
            return List.copyOf(result);
        }

        List<String> bfs(String start) {
            LinkedHashSet<String> visited = new LinkedHashSet<>();
            ArrayList<String> queue = new ArrayList<>();
            ArrayList<String> result = new ArrayList<>();
            visited.add(start);
            queue.add(start);
            for (int index = 0; index < queue.size(); index++) {
                String node = queue.get(index);
                result.add(node);
                for (String neighbor : neighbors(node)) if (visited.add(neighbor)) queue.add(neighbor);
            }
            return result;
        }

        List<String> dfs(String start) {
            LinkedHashSet<String> visited = new LinkedHashSet<>();
            ArrayList<String> stack = new ArrayList<>();
            ArrayList<String> result = new ArrayList<>();
            stack.add(start);
            while (!stack.isEmpty()) {
                String node = stack.remove(stack.size() - 1);
                if (!visited.add(node)) continue;
                result.add(node);
                List<String> neighbors = neighbors(node);
                for (int i = neighbors.size() - 1; i >= 0; i--) {
                    if (!visited.contains(neighbors.get(i))) stack.add(neighbors.get(i));
                }
            }
            return result;
        }

        private static Edge canonical(String left, String right) {
            return left.compareTo(right) <= 0 ? new Edge(left, right) : new Edge(right, left);
        }
    }

    private static final class CountingGraph implements TraversalGraph {
        private final LinkedHashMap<String, LinkedHashSet<String>> adjacency = new LinkedHashMap<>();
        private int neighborReads;

        void addNode(String node) { adjacency.computeIfAbsent(node, ignored -> new LinkedHashSet<>()); }
        void addEdge(String left, String right) {
            addNode(left);
            addNode(right);
            adjacency.get(left).add(right);
            adjacency.get(right).add(left);
        }
        void removeNode(String node) {
            LinkedHashSet<String> neighbors = adjacency.get(node);
            if (neighbors == null) throw new NodeNotFoundError(node);
            for (String neighbor : List.copyOf(neighbors)) adjacency.get(neighbor).remove(node);
            adjacency.remove(node);
        }
        @Override public boolean hasNode(String node) { return adjacency.containsKey(node); }
        @Override public List<String> nodes() { return List.copyOf(adjacency.keySet()); }
        @Override public List<String> neighbors(String node) {
            neighborReads++;
            LinkedHashSet<String> result = adjacency.get(node);
            if (result == null) throw new NodeNotFoundError(node);
            return List.copyOf(result);
        }
        @Override public int size() { return adjacency.size(); }
    }
}
