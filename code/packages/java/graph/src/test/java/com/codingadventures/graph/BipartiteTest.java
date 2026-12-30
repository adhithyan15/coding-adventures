package com.codingadventures.graph;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Random;
import java.util.Set;

final class BipartiteTest {
    private static final List<String> LABELS = List.of("", "A", "B", "C", "é");

    private BipartiteTest() {}

    static void register(Suite suite) {
        test(suite, "bipartiteDirectSemantics", BipartiteTest::directSemantics);
        test(suite, "bipartiteFiniteColorAssignments", BipartiteTest::finiteColorAssignments);
        test(suite, "bipartiteSeededHistories", BipartiteTest::seededHistories);
        test(suite, "bipartiteByteCorpus", BipartiteTest::byteCorpus);
        test(suite, "bipartiteSamePredicateNegatives", BipartiteTest::samePredicateNegatives);
        test(suite, "bipartiteDeepChain", BipartiteTest::deepChain);
    }

    private static void test(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError error) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, error.getMessage());
            } catch (RuntimeException | Error error) {
                throw error;
            } catch (Throwable error) {
                throw new AssertionError(error);
            }
        });
    }

    private static void directSemantics() {
        Graph graph = new Graph();
        expectThrown(() -> Bipartite.isBipartite(null)).toThrow(NullPointerException.class);
        expect(Bipartite.isBipartite(graph)).toBeTrue();
        graph.addNode("isolated");
        graph.addEdge("", "é", 0.0);
        graph.addEdge("é", "A", 1.0);
        expect(Bipartite.isBipartite(graph)).toBeTrue();
        graph.addEdge("A", "", 0.0);
        expect(Bipartite.isBipartite(graph)).toBeFalse();
        graph.removeEdge("A", "");
        expect(Bipartite.isBipartite(graph)).toBeTrue();
        graph.addEdge("isolated", "isolated", 0.0);
        expect(Bipartite.isBipartite(graph)).toBeFalse();
        graph.removeEdge("isolated", "isolated");
        expect(Bipartite.isBipartite(graph)).toBeTrue();
        graph.addEdge("A", "B", 0.0);
        graph.addEdge("B", "");
        expect(Bipartite.isBipartite(graph)).toBeTrue(); // four-cycle
        graph.removeNode("B");
        graph.addNode("B");
        expect(Bipartite.isBipartite(graph)).toBeTrue();
    }

    private static void finiteColorAssignments() {
        List<Edge> possible = new ArrayList<>();
        for (int left = 0; left < LABELS.size(); left++) {
            for (int right = left + 1; right < LABELS.size(); right++) {
                possible.add(Edge.of(LABELS.get(left), LABELS.get(right)));
            }
        }
        for (int mask = 0; mask < 1 << possible.size(); mask++) {
            for (int order = 0; order < 2; order++) {
                Model model = new Model();
                Graph graph = new Graph();
                for (int index = 0; index < LABELS.size(); index++) {
                    String node = LABELS.get(order == 0 ? index : LABELS.size() - 1 - index);
                    model.nodes.add(node);
                    graph.addNode(node);
                }
                for (int index = 0; index < possible.size(); index++) {
                    if ((mask & (1 << index)) != 0) {
                        Edge edge = possible.get(index);
                        model.edges.add(edge);
                        graph.addEdge(edge.left, edge.right, index % 2 == 0 ? 0.0 : 1.0);
                    }
                }
                assertModel(model, graph, "mask=" + mask + " order=" + order);
            }
        }
    }

    private static void seededHistories() {
        for (int seed = 0; seed < 128; seed++) {
            Random random = new Random(seed);
            Model model = new Model();
            Graph graph = new Graph();
            for (int step = 0; step < 24; step++) {
                apply(model, graph, random.nextInt(4), random.nextInt(5), random.nextInt(5), random.nextInt(2));
                assertModel(model, graph, "seed=" + seed + " step=" + step);
            }
        }
    }

    private static void byteCorpus() {
        String selected = System.getenv("JAVA_BIPARTITE_FUZZ_SEED");
        int first = 0;
        int last = 255;
        if (selected != null) {
            first = Integer.parseInt(selected);
            if (first < 0 || first > 255) {
                throw new IllegalArgumentException("JAVA_BIPARTITE_FUZZ_SEED must be 0..255");
            }
            last = first;
        }
        for (int seed = first; seed <= last; seed++) {
            long state = Integer.toUnsignedLong(seed) + 0x9e3779b9L;
            Model model = new Model();
            Graph graph = new Graph();
            for (int step = 0; step < 16; step++) {
                int[] words = new int[4];
                for (int index = 0; index < words.length; index++) {
                    state ^= state << 13;
                    state ^= state >>> 17;
                    state ^= state << 5;
                    words[index] = (int) (state & 0xff);
                }
                apply(model, graph, words[0] % 4, words[1] % 5, words[2] % 5, words[3] % 2);
                assertModel(model, graph, "byte-seed=" + seed + " step=" + step);
            }
        }
    }

    private static void samePredicateNegatives() {
        Model model = new Model();
        Graph graph = new Graph();
        model.nodes.addAll(List.of("A", "B", "C"));
        for (String node : model.nodes) {
            graph.addNode(node);
        }
        expect(accepts(model, Bipartite.isBipartite(graph))).toBeTrue();
        expect(accepts(model, false)).toBeFalse(); // fabricated extra cycle
        for (Edge edge : List.of(Edge.of("A", "B"), Edge.of("B", "C"), Edge.of("A", "C"))) {
            model.edges.add(edge);
            graph.addEdge(edge.left, edge.right);
        }
        expect(accepts(model, Bipartite.isBipartite(graph))).toBeTrue();
        expect(accepts(model, true)).toBeFalse(); // skipped edge or stale pre-write result
    }

    private static void deepChain() {
        Graph graph = new Graph();
        graph.addNode("n0");
        for (int index = 1; index <= 12_000; index++) {
            graph.addEdge("n" + (index - 1), "n" + index, index % 2 == 0 ? 0.0 : 1.0);
        }
        expect(Bipartite.isBipartite(graph)).toBeTrue();
        graph.addEdge("n0", "n12000"); // even-length path plus closing edge
        expect(Bipartite.isBipartite(graph)).toBeFalse();
    }

    private static void apply(Model model, Graph graph, int action, int leftIndex, int rightIndex, int weightBit) {
        String left = LABELS.get(leftIndex);
        String right = LABELS.get(rightIndex);
        Edge edge = Edge.of(left, right);
        switch (action) {
            case 0 -> {
                model.nodes.add(left);
                graph.addNode(left);
            }
            case 1 -> {
                if (model.nodes.remove(left)) {
                    model.edges.removeIf(candidate -> candidate.left.equals(left) || candidate.right.equals(left));
                    graph.removeNode(left);
                }
            }
            case 2 -> {
                model.nodes.add(left);
                model.nodes.add(right);
                model.edges.add(edge);
                graph.addEdge(left, right, weightBit == 0 ? 0.0 : 1.0);
            }
            case 3 -> {
                if (model.edges.remove(edge)) {
                    graph.removeEdge(left, right);
                }
            }
            default -> throw new AssertionError(action);
        }
    }

    private static void assertModel(Model model, Graph graph, String location) {
        List<String> nodesBefore = graph.nodes();
        List<Graph.WeightedEdge> edgesBefore = graph.edges();
        if (!accepts(model, Bipartite.isBipartite(graph))) {
            throw new AssertionError("bipartite mismatch at " + location + ": nodes=" + model.nodes + " edges=" + model.edges);
        }
        expect(graph.nodes()).toEqual(nodesBefore);
        if (!graph.edges().equals(edgesBefore)) {
            throw new AssertionError("query mutated edges at " + location);
        }
    }

    private static boolean accepts(Model model, boolean result) {
        return model.twoColorable() == result;
    }

    private record Edge(String left, String right) {
        static Edge of(String left, String right) {
            return left.compareTo(right) <= 0 ? new Edge(left, right) : new Edge(right, left);
        }
    }

    private static final class Model {
        final Set<String> nodes = new LinkedHashSet<>();
        final Set<Edge> edges = new HashSet<>();

        boolean twoColorable() {
            List<String> order = new ArrayList<>(nodes);
            for (int assignment = 0; assignment < 1 << order.size(); assignment++) {
                boolean valid = true;
                for (Edge edge : edges) {
                    int left = order.indexOf(edge.left);
                    int right = order.indexOf(edge.right);
                    if (((assignment >>> left) & 1) == ((assignment >>> right) & 1)) {
                        valid = false;
                        break;
                    }
                }
                if (valid) {
                    return true;
                }
            }
            return false;
        }
    }
}
