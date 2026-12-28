package com.codingadventures.graph;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.OptionalDouble;

/** Deterministic Kruskal minimum spanning forest for undirected weighted graphs. */
public final class MinimumSpanningForest {
    private MinimumSpanningForest() {}

    private static final Comparator<Graph.WeightedEdge> EDGE_ORDER = Comparator
            .comparingDouble(Graph.WeightedEdge::weight)
            .thenComparing(Graph.WeightedEdge::leftNode)
            .thenComparing(Graph.WeightedEdge::rightNode);

    /**
     * Returns a forest spanning each connected component. Equal-weight edges
     * are ordered by canonical endpoint names, independent of insertion order.
     */
    public static MinimumSpanningForestResult compute(UndirectedWeightedGraph graph) {
        Objects.requireNonNull(graph, "graph");
        List<String> nodes = List.copyOf(graph.nodes());
        Map<String, String> parent = new HashMap<>();
        Map<String, Integer> rank = new HashMap<>();
        for (String node : nodes) {
            parent.put(node, node);
            rank.put(node, 0);
        }
        List<Graph.WeightedEdge> candidates = new ArrayList<>(graph.edges());
        candidates.sort(EDGE_ORDER);

        List<Graph.WeightedEdge> selected = new ArrayList<>();
        int components = nodes.size();
        double sum = 0.0;
        boolean overflow = false;
        for (Graph.WeightedEdge edge : candidates) {
            String left = find(parent, edge.leftNode());
            String right = find(parent, edge.rightNode());
            if (left.equals(right)) continue;
            union(parent, rank, left, right);
            selected.add(edge);
            components--;
            if (!overflow) {
                double next = sum + edge.weight();
                if (!Double.isFinite(next)) overflow = true;
                else sum = next;
            }
        }
        return new MinimumSpanningForestResult(selected, components,
                overflow ? MinimumSpanningForestResult.SumStatus.OVERFLOW : MinimumSpanningForestResult.SumStatus.FINITE,
                overflow ? OptionalDouble.empty() : OptionalDouble.of(sum));
    }

    private static String find(Map<String, String> parent, String node) {
        String p = parent.get(node);
        if (p == null) throw new IllegalArgumentException("Edge endpoint is not a graph node: " + node);
        if (!p.equals(node)) parent.put(node, find(parent, p));
        return parent.get(node);
    }

    private static void union(Map<String, String> parent, Map<String, Integer> rank, String left, String right) {
        int leftRank = rank.get(left), rightRank = rank.get(right);
        if (leftRank < rightRank) parent.put(left, right);
        else if (leftRank > rightRank) parent.put(right, left);
        else {
            parent.put(right, left);
            rank.put(left, leftRank + 1);
        }
    }
}
