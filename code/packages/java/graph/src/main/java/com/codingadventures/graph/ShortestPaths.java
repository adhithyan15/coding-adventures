package com.codingadventures.graph;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.PriorityQueue;
import java.util.Set;

/** Deterministic Dijkstra shortest paths over a {@link WeightedGraph}. */
public final class ShortestPaths {
    private ShortestPaths() {}

    /**
     * Finds a minimum-weight path. Equal-cost alternatives retain the first path found
     * by adjacency insertion order. Missing start is checked before missing end.
     * An overflow result means the endpoints are connected, but every path's sum
     * exceeds the finite {@code double} range.
     */
    public static ShortestPathResult shortestPath(WeightedGraph graph, String start, String end) {
        if (!graph.hasNode(start)) throw new NodeNotFoundError(start);
        if (!graph.hasNode(end)) throw new NodeNotFoundError(end);
        if (start.equals(end)) return ShortestPathResult.finite(List.of(start), 0.0);

        Map<String, Double> distances = new HashMap<>();
        Map<String, String> previous = new HashMap<>();
        PriorityQueue<QueueEntry> queue = new PriorityQueue<>(Comparator
                .comparingDouble(QueueEntry::distance).thenComparingLong(QueueEntry::order));
        long order = 0;
        distances.put(start, 0.0);
        queue.add(new QueueEntry(start, 0.0, order++));
        boolean overflowReachable = false;

        while (!queue.isEmpty()) {
            QueueEntry entry = queue.remove();
            if (Double.compare(entry.distance(), distances.getOrDefault(entry.node(), Double.POSITIVE_INFINITY)) != 0) {
                continue;
            }
            if (entry.node().equals(end)) {
                return ShortestPathResult.finite(reconstruct(previous, start, end), entry.distance());
            }
            for (String neighbor : graph.neighbors(entry.node())) {
                double candidate = entry.distance() + graph.edgeWeight(entry.node(), neighbor);
                if (!Double.isFinite(candidate)) {
                    if (canReach(graph, neighbor, end)) overflowReachable = true;
                    continue;
                }
                double best = distances.getOrDefault(neighbor, Double.POSITIVE_INFINITY);
                if (candidate < best) {
                    distances.put(neighbor, candidate);
                    previous.put(neighbor, entry.node());
                    queue.add(new QueueEntry(neighbor, candidate, order++));
                }
            }
        }

        return overflowReachable ? ShortestPathResult.overflow() : ShortestPathResult.disconnected();
    }

    private static boolean canReach(WeightedGraph graph, String start, String target) {
        ArrayDeque<String> pending = new ArrayDeque<>();
        Set<String> seen = new HashSet<>();
        pending.add(start);
        seen.add(start);
        while (!pending.isEmpty()) {
            String node = pending.remove();
            if (node.equals(target)) return true;
            for (String neighbor : graph.neighbors(node)) {
                if (seen.add(neighbor)) pending.add(neighbor);
            }
        }
        return false;
    }

    private static List<String> reconstruct(Map<String, String> previous, String start, String end) {
        ArrayList<String> path = new ArrayList<>();
        for (String node = end; node != null; node = previous.get(node)) {
            path.add(node);
            if (node.equals(start)) break;
        }
        java.util.Collections.reverse(path);
        return path;
    }

    private record QueueEntry(String node, double distance, long order) {}
}
