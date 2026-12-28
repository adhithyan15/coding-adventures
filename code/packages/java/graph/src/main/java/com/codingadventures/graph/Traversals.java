package com.codingadventures.graph;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.NoSuchElementException;
import java.util.Set;

public final class Traversals {
    private Traversals() {}

    public static List<String> breadthFirst(TraversalGraph graph, String startNode) {
        ensureNode(graph, startNode);

        Set<String> visited = new LinkedHashSet<>();
        ArrayDeque<String> queue = new ArrayDeque<>();
        List<String> order = new ArrayList<>();
        visited.add(startNode);
        queue.addLast(startNode);

        while (!queue.isEmpty()) {
            String node = queue.removeFirst();
            order.add(node);
            for (String neighbor : graph.neighbors(node)) {
                if (visited.add(neighbor)) {
                    queue.addLast(neighbor);
                }
            }
        }

        return order;
    }

    public static List<String> depthFirst(TraversalGraph graph, String startNode) {
        ensureNode(graph, startNode);

        Set<String> visited = new LinkedHashSet<>();
        ArrayDeque<String> stack = new ArrayDeque<>();
        List<String> order = new ArrayList<>();
        stack.addLast(startNode);

        while (!stack.isEmpty()) {
            String node = stack.removeLast();
            if (!visited.add(node)) {
                continue;
            }
            order.add(node);

            List<String> neighbors = graph.neighbors(node);
            for (int index = neighbors.size() - 1; index >= 0; index--) {
                String neighbor = neighbors.get(index);
                if (!visited.contains(neighbor)) {
                    stack.addLast(neighbor);
                }
            }
        }

        return order;
    }

    /**
     * Create a lazy breadth-first traversal iterator. The start node is
     * validated immediately. The iterator returns each node before reading
     * that node's neighbors, so sequential mutations made before the next
     * {@code hasNext()} expansion are visible.
     */
    public static Iterator<String> breadthFirstIterator(TraversalGraph graph, String startNode) {
        ensureNode(graph, startNode);
        return new TraversalIterator(graph, startNode, false);
    }

    /**
     * Create a lazy depth-first traversal iterator. The start node is
     * validated immediately. The iterator returns each node before reading
     * that node's neighbors, so sequential mutations made before the next
     * {@code hasNext()} expansion are visible.
     */
    public static Iterator<String> depthFirstIterator(TraversalGraph graph, String startNode) {
        ensureNode(graph, startNode);
        return new TraversalIterator(graph, startNode, true);
    }

    public static Set<String> reachable(TraversalGraph graph, String startNode) {
        LinkedHashSet<String> reachable = new LinkedHashSet<>(breadthFirst(graph, startNode));
        reachable.remove(startNode);
        return reachable;
    }

    public static boolean isConnected(TraversalGraph graph) {
        if (graph.size() == 0) {
            return true;
        }
        return breadthFirst(graph, graph.nodes().get(0)).size() == graph.size();
    }

    public static List<Set<String>> connectedComponents(TraversalGraph graph) {
        LinkedHashSet<String> remaining = new LinkedHashSet<>(graph.nodes());
        List<Set<String>> components = new ArrayList<>();

        while (!remaining.isEmpty()) {
            String startNode = remaining.iterator().next();
            LinkedHashSet<String> component = new LinkedHashSet<>(breadthFirst(graph, startNode));
            components.add(component);
            remaining.removeAll(component);
        }

        return components;
    }

    private static void ensureNode(TraversalGraph graph, String node) {
        if (!graph.hasNode(node)) {
            throw new NodeNotFoundError(node);
        }
    }

    private static final class TraversalIterator implements Iterator<String> {
        private final TraversalGraph graph;
        private final boolean depthFirst;
        private final Set<String> visited = new LinkedHashSet<>();
        private final ArrayDeque<String> pending = new ArrayDeque<>();
        private String currentNode;
        private String nextNode;
        private boolean expandCurrent;

        private TraversalIterator(TraversalGraph graph, String startNode, boolean depthFirst) {
            this.graph = graph;
            this.depthFirst = depthFirst;
            pending.addLast(startNode);
            if (!depthFirst) {
                visited.add(startNode);
            }
        }

        @Override
        public boolean hasNext() {
            if (nextNode != null) {
                if (graph.hasNode(nextNode)) {
                    return true;
                }
                nextNode = null;
            }

            if (expandCurrent) {
                expandCurrent = false;
                if (graph.hasNode(currentNode)) {
                    List<String> neighbors = graph.neighbors(currentNode);
                    if (depthFirst) {
                        for (int index = neighbors.size() - 1; index >= 0; index--) {
                            String neighbor = neighbors.get(index);
                            if (!visited.contains(neighbor)) {
                                pending.addLast(neighbor);
                            }
                        }
                    } else {
                        for (String neighbor : neighbors) {
                            if (visited.add(neighbor)) {
                                pending.addLast(neighbor);
                            }
                        }
                    }
                }
            }

            while (!pending.isEmpty()) {
                String candidate = depthFirst ? pending.removeLast() : pending.removeFirst();
                if (!graph.hasNode(candidate)) {
                    continue;
                }
                if (depthFirst && visited.contains(candidate)) {
                    continue;
                }
                nextNode = candidate;
                return true;
            }

            return false;
        }

        @Override
        public String next() {
            if (!hasNext()) {
                throw new NoSuchElementException();
            }
            String result = nextNode;
            nextNode = null;
            if (depthFirst) {
                visited.add(result);
            }
            currentNode = result;
            expandCurrent = true;
            return result;
        }
    }
}
