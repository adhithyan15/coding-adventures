package com.codingadventures.graph;

import static com.codingadventures.testbootstrap.l0.Expect.expect;
import static com.codingadventures.testbootstrap.l0.Expect.expectThrown;

import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.Expect;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/** Independent vertex-deletion model for the iterative cut-vertex query. */
public final class ArticulationPointsTest {
    private ArticulationPointsTest() {}

    static void addTo(Suite suite) {
        add(suite, "articulationDirectCases", ArticulationPointsTest::directCases);
        add(suite, "articulationFiniteK5", ArticulationPointsTest::finiteK5);
        add(suite, "articulationSeededReplay", ArticulationPointsTest::seededReplay);
        add(suite, "articulationByteCorpus", ArticulationPointsTest::byteCorpus);
        add(suite, "articulationDeepPath", ArticulationPointsTest::deepPath);
    }

    private static void add(Suite suite, String id, Expect.ThrowingRunnable body) {
        suite.add(id, ctx -> {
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

    private record Pair(String first, String second) {
        static Pair of(String a, String b) {
            return a.compareTo(b) <= 0 ? new Pair(a, b) : new Pair(b, a);
        }
    }

    private record Edge(String first, String second, double weight) {}

    private static final class Model {
        final Set<String> nodes = new LinkedHashSet<>();
        final Map<Pair, Edge> edges = new LinkedHashMap<>();

        void addEdge(String a, String b, double weight) {
            nodes.add(a);
            nodes.add(b);
            edges.put(Pair.of(a, b), new Edge(a, b, weight));
        }

        void removeNode(String node) {
            nodes.remove(node);
            edges.entrySet().removeIf(entry ->
                    entry.getKey().first().equals(node) || entry.getKey().second().equals(node));
        }

        int componentsWithout(String removed) {
            Set<String> remaining = new LinkedHashSet<>(nodes);
            remaining.remove(removed);
            int count = 0;
            while (!remaining.isEmpty()) {
                String start = remaining.iterator().next();
                remaining.remove(start);
                ArrayDeque<String> queue = new ArrayDeque<>();
                queue.add(start);
                while (!queue.isEmpty()) {
                    String current = queue.removeFirst();
                    for (Edge edge : edges.values()) {
                        String neighbor = null;
                        if (edge.first().equals(current)) {
                            neighbor = edge.second();
                        } else if (edge.second().equals(current)) {
                            neighbor = edge.first();
                        }
                        if (neighbor != null && remaining.remove(neighbor)) queue.addLast(neighbor);
                    }
                }
                count++;
            }
            return count;
        }

        Set<String> expected() {
            Set<String> result = new LinkedHashSet<>();
            int before = componentsWithout(null);
            for (String node : nodes) {
                if (componentsWithout(node) > before) result.add(node);
            }
            return result;
        }
    }

    private static boolean accepts(Model model, Set<String> answer) {
        return model.expected().equals(answer);
    }

    private static void check(Graph graph, Model model, String context) {
        List<String> nodesBefore = graph.nodes();
        List<Graph.WeightedEdge> edgesBefore = graph.edges();
        Set<String> actual = ArticulationPoints.articulationPoints(graph);
        if (!accepts(model, actual)) {
            throw new AssertionError(context + ": expected " + model.expected() + ", got " + actual);
        }
        expect(graph.nodes()).toEqual(nodesBefore);
        if (!graph.edges().equals(edgesBefore)) {
            throw new AssertionError(context + ": weighted edges changed");
        }
    }

    private static void directCases() {
        expectThrown(() -> ArticulationPoints.articulationPoints(null))
                .toThrow(NullPointerException.class);
        Graph empty = new Graph();
        expect(ArticulationPoints.articulationPoints(empty)).toBe(Set.of());

        Graph graph = new Graph();
        Model model = new Model();
        for (String node : List.of("", "東京", "leaf", "isolate")) {
            graph.addNode(node);
            model.nodes.add(node);
        }
        graph.addEdge("", "東京", 0);
        model.addEdge("", "東京", 0);
        graph.addEdge("東京", "leaf", 2);
        model.addEdge("東京", "leaf", 2);
        graph.addEdge("isolate", "isolate", 0);
        model.addEdge("isolate", "isolate", 0);
        check(graph, model, "direct chain and isolated loop");
        expect(ArticulationPoints.articulationPoints(graph)).toBe(Set.of("東京"));
        expectThrown(() -> ArticulationPoints.articulationPoints(graph).add("new"))
                .toThrow(UnsupportedOperationException.class);

        graph.addEdge("", "leaf", 0);
        model.addEdge("", "leaf", 0);
        check(graph, model, "cycle removes cut");
        graph.removeEdge("", "leaf");
        model.edges.remove(Pair.of("", "leaf"));
        check(graph, model, "edge removal restores cut");
        graph.removeNode("leaf");
        model.removeNode("leaf");
        check(graph, model, "node removal");
        graph.addNode("leaf");
        model.nodes.add("leaf");
        check(graph, model, "node re-addition");

        Graph star = new Graph();
        Model starModel = new Model();
        star.addEdge("root", "a", 0);
        starModel.addEdge("root", "a", 0);
        star.addEdge("root", "b", 1);
        starModel.addEdge("root", "b", 1);
        check(star, starModel, "root two children");
        expect(ArticulationPoints.articulationPoints(star)).toBe(Set.of("root"));

        Model fabricated = new Model();
        fabricated.addEdge("A", "B", 0);
        fabricated.addEdge("B", "C", 1);
        expect(accepts(fabricated, Set.of())).toBeFalse();
        expect(accepts(fabricated, Set.of("B"))).toBeTrue();
        fabricated.addEdge("A", "C", 0);
        expect(accepts(fabricated, Set.of("B"))).toBeFalse();
    }

    private static void finiteK5() {
        List<Pair> pairs = new ArrayList<>();
        for (int left = 0; left < 5; left++) {
            for (int right = left + 1; right < 5; right++) {
                pairs.add(Pair.of(Integer.toString(left), Integer.toString(right)));
            }
        }
        for (int mask = 0; mask < 1_024; mask++) {
            Model model = new Model();
            for (int node = 0; node < 5; node++) model.nodes.add(Integer.toString(node));
            for (int bit = 0; bit < pairs.size(); bit++) {
                if ((mask & (1 << bit)) != 0) {
                    Pair pair = pairs.get(bit);
                    model.addEdge(pair.first(), pair.second(), (bit & 1) == 0 ? 0 : 2);
                }
            }
            for (boolean reverse : List.of(false, true)) {
                Graph graph = new Graph();
                for (int i = 0; i < 5; i++) {
                    graph.addNode(Integer.toString(reverse ? 4 - i : i));
                }
                for (Edge edge : model.edges.values()) {
                    graph.addEdge(edge.first(), edge.second(), edge.weight());
                }
                check(graph, model, "mask=" + mask + " reverse=" + reverse);
            }
        }
    }

    private static void apply(Graph graph, Model model, int action, String a, String b, double weight) {
        if (action == 0) {
            graph.addNode(a);
            model.nodes.add(a);
        } else if (action == 1) {
            if (model.nodes.contains(a)) {
                graph.removeNode(a);
                model.removeNode(a);
            }
        } else if (action == 2) {
            graph.addEdge(a, b, weight);
            model.addEdge(a, b, weight);
        } else if (model.edges.containsKey(Pair.of(a, b))) {
            graph.removeEdge(a, b);
            model.edges.remove(Pair.of(a, b));
        }
    }

    private static int advance(int value) {
        value ^= value << 13;
        value ^= value >>> 17;
        value ^= value << 5;
        return value;
    }

    private static void seededReplay() {
        for (int seed = 0; seed < 128; seed++) {
            Graph graph = new Graph();
            Model model = new Model();
            int state = seed + 1;
            for (int step = 0; step < 24; step++) {
                state = advance(state);
                int action = (state & 0x7fffffff) % 4;
                state = advance(state);
                String a = Integer.toString((state & 0x7fffffff) % 5);
                state = advance(state);
                String b = Integer.toString((state & 0x7fffffff) % 5);
                apply(graph, model, action, a, b, (state & 1) == 0 ? 0 : 3);
                check(graph, model, "seed=" + seed + " step=" + step);
            }
        }
    }

    private static void byteCorpus() {
        String selected = System.getenv("GRAPH_ARTICULATION_FUZZ_SEED");
        int first = 0;
        int last = 255;
        if (selected != null) {
            try {
                first = Integer.parseInt(selected);
            } catch (NumberFormatException e) {
                throw new IllegalArgumentException("GRAPH_ARTICULATION_FUZZ_SEED must be 0..255", e);
            }
            if (first < 0 || first > 255) {
                throw new IllegalArgumentException("GRAPH_ARTICULATION_FUZZ_SEED must be 0..255");
            }
            last = first;
        }
        for (int seed = first; seed <= last; seed++) {
            Graph graph = new Graph();
            Model model = new Model();
            byte[] corpus = new byte[16];
            int state = seed + 1;
            for (int step = 0; step < corpus.length; step++) {
                state = (state * 73 + 41) & 255;
                corpus[step] = (byte) state;
            }
            for (int step = 0; step < corpus.length; step++) {
                int value = Byte.toUnsignedInt(corpus[step]);
                int action = value & 3;
                String a = Integer.toString((value >>> 2) % 5);
                String b = Integer.toString((value >>> 5) % 5);
                apply(graph, model, action, a, b, (value & 16) == 0 ? 0 : 3);
                check(graph, model, "byte seed=" + seed + " step=" + step);
            }
        }
    }

    private static void deepPath() {
        Graph graph = new Graph();
        for (int node = 0; node < 12_000; node++) {
            graph.addEdge(Integer.toString(node), Integer.toString(node + 1), (node & 1) == 0 ? 0 : 1);
        }
        Set<String> cuts = ArticulationPoints.articulationPoints(graph);
        expect(cuts.size()).toBe(11_999);
        expect(cuts.contains("1")).toBeTrue();
        expect(cuts.contains("11999")).toBeTrue();
        expect(cuts.contains("0")).toBeFalse();
        expect(cuts.contains("12000")).toBeFalse();
        graph.addEdge("0", "2", 0);
        expect(ArticulationPoints.articulationPoints(graph).contains("1")).toBeFalse();
    }
}
