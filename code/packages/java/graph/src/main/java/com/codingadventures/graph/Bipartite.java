package com.codingadventures.graph;

import java.util.ArrayDeque;
import java.util.HashMap;
import java.util.Map;
import java.util.Objects;

/** Nonmutating two-color query for the concrete undirected {@link Graph}. */
public final class Bipartite {
    private Bipartite() {}

    /** Return whether every connected component admits a two-color assignment. */
    public static boolean isBipartite(Graph graph) {
        Objects.requireNonNull(graph, "graph");
        Map<String, Boolean> colors = new HashMap<>();
        ArrayDeque<String> queue = new ArrayDeque<>();

        for (String root : graph.nodes()) {
            if (colors.containsKey(root)) {
                continue;
            }
            colors.put(root, false);
            queue.addLast(root);
            while (!queue.isEmpty()) {
                String node = queue.removeFirst();
                boolean color = colors.get(node);
                for (String neighbor : graph.neighbors(node)) {
                    if (!colors.containsKey(neighbor)) {
                        colors.put(neighbor, !color);
                        queue.addLast(neighbor);
                    } else if (colors.get(neighbor) == color) {
                        return false;
                    }
                }
            }
        }
        return true;
    }
}
