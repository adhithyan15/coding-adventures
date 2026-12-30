package com.codingadventures.graph;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;

/** Cut vertices of a concrete undirected Graph. */
public final class ArticulationPoints {
    private ArticulationPoints() {}

    private static final class Frame {
        final String node;
        final String parent;
        final List<String> neighbors;
        int nextNeighbor;
        int children;

        Frame(String node, String parent, List<String> neighbors) {
            this.node = node;
            this.parent = parent;
            this.neighbors = neighbors;
        }
    }

    /**
     * Return vertices whose removal increases the number of connected components.
     *
     * <p>The graph's public read API uses nonnull String labels. The returned set
     * is detached, unmodifiable, and has no promised iteration order.
     */
    public static Set<String> articulationPoints(Graph graph) {
        Objects.requireNonNull(graph, "graph");
        Map<String, Integer> discovery = new HashMap<>();
        Map<String, Integer> low = new HashMap<>();
        Set<String> cuts = new HashSet<>();
        ArrayDeque<Frame> stack = new ArrayDeque<>();
        int clock = 0;

        for (String root : graph.nodes()) {
            if (discovery.containsKey(root)) {
                continue;
            }
            discovery.put(root, clock);
            low.put(root, clock++);
            stack.push(new Frame(root, null, new ArrayList<>(graph.neighbors(root))));

            while (!stack.isEmpty()) {
                Frame frame = stack.peek();
                if (frame.nextNeighbor < frame.neighbors.size()) {
                    String neighbor = frame.neighbors.get(frame.nextNeighbor++);
                    if (neighbor.equals(frame.parent)) {
                        continue;
                    }
                    Integer seen = discovery.get(neighbor);
                    if (seen == null) {
                        frame.children++;
                        discovery.put(neighbor, clock);
                        low.put(neighbor, clock++);
                        stack.push(new Frame(
                                neighbor, frame.node, new ArrayList<>(graph.neighbors(neighbor))));
                    } else {
                        low.put(frame.node, Math.min(low.get(frame.node), seen));
                    }
                    continue;
                }

                stack.pop();
                if (frame.parent == null) {
                    if (frame.children > 1) {
                        cuts.add(frame.node);
                    }
                    continue;
                }
                Frame parent = stack.peek();
                low.put(parent.node, Math.min(low.get(parent.node), low.get(frame.node)));
                if (parent.parent != null && low.get(frame.node) >= discovery.get(parent.node)) {
                    cuts.add(parent.node);
                }
            }
        }
        return Set.copyOf(cuts);
    }
}
