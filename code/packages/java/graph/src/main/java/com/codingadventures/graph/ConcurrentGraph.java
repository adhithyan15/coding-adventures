package com.codingadventures.graph;

import java.util.Collections;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;

/**
 * A synchronized owner for an undirected weighted {@link Graph}.
 *
 * <p>The monitor protects every access to the private graph. A single method
 * call is atomic; a sequence of calls is not a transaction. Algorithms first
 * make a detached topology and property-map copy while holding the monitor,
 * then do their longer computation without blocking writers. Property values
 * are intentionally shallow-copied, so callers remain responsible for safe
 * publication and concurrent access to mutable values stored in those maps.
 */
public final class ConcurrentGraph {
    private final Object monitor = new Object();
    private final Graph graph = new Graph();

    public int size() {
        synchronized (monitor) { return graph.size(); }
    }

    public boolean hasNode(String node) {
        Objects.requireNonNull(node, "node");
        synchronized (monitor) { return graph.hasNode(node); }
    }

    public List<String> nodes() {
        synchronized (monitor) { return graph.nodes(); }
    }

    /** Returns an iterator over a detached, immutable node-list snapshot. */
    public Iterator<String> nodeIterator() {
        return nodes().iterator();
    }

    public void addNode(String node) {
        Objects.requireNonNull(node, "node");
        synchronized (monitor) { graph.addNode(node); }
    }

    public void addNode(String node, Map<String, Object> properties) {
        Objects.requireNonNull(node, "node");
        Map<String, Object> copied = copyInput(properties);
        synchronized (monitor) { graph.addNode(node, copied); }
    }

    public void removeNode(String node) {
        Objects.requireNonNull(node, "node");
        synchronized (monitor) { graph.removeNode(node); }
    }

    public void addEdge(String leftNode, String rightNode) {
        requireEndpoints(leftNode, rightNode);
        synchronized (monitor) { graph.addEdge(leftNode, rightNode); }
    }

    public void addEdge(String leftNode, String rightNode, double weight) {
        requireEndpoints(leftNode, rightNode);
        // Graph rejects bad weights before creating either endpoint.
        validateWeight(weight);
        synchronized (monitor) { graph.addEdge(leftNode, rightNode, weight); }
    }

    public void addEdge(String leftNode, String rightNode, double weight, Map<String, Object> properties) {
        requireEndpoints(leftNode, rightNode);
        validateWeight(weight);
        Map<String, Object> copied = copyInput(properties);
        synchronized (monitor) { graph.addEdge(leftNode, rightNode, weight, copied); }
    }

    public void removeEdge(String leftNode, String rightNode) {
        requireEndpoints(leftNode, rightNode);
        synchronized (monitor) { graph.removeEdge(leftNode, rightNode); }
    }

    public boolean hasEdge(String leftNode, String rightNode) {
        requireEndpoints(leftNode, rightNode);
        synchronized (monitor) { return graph.hasEdge(leftNode, rightNode); }
    }

    public double edgeWeight(String leftNode, String rightNode) {
        requireEndpoints(leftNode, rightNode);
        synchronized (monitor) { return graph.edgeWeight(leftNode, rightNode); }
    }

    public List<Graph.WeightedEdge> edges() {
        synchronized (monitor) { return List.copyOf(graph.edges()); }
    }

    /** Returns an iterator over a detached, immutable edge-list snapshot. */
    public Iterator<Graph.WeightedEdge> edgeIterator() {
        return edges().iterator();
    }

    public List<String> neighbors(String node) {
        Objects.requireNonNull(node, "node");
        synchronized (monitor) { return graph.neighbors(node); }
    }

    /** Returns an iterator over a detached, immutable neighbor-list snapshot. */
    public Iterator<String> neighborIterator(String node) {
        return neighbors(node).iterator();
    }

    public Map<String, Object> graphProperties() {
        synchronized (monitor) { return graph.graphProperties(); }
    }

    public void setGraphProperty(String key, Object value) {
        synchronized (monitor) { graph.setGraphProperty(key, value); }
    }

    public void removeGraphProperty(String key) {
        synchronized (monitor) { graph.removeGraphProperty(key); }
    }

    public Map<String, Object> nodeProperties(String node) {
        Objects.requireNonNull(node, "node");
        synchronized (monitor) { return graph.nodeProperties(node); }
    }

    public void setNodeProperty(String node, String key, Object value) {
        Objects.requireNonNull(node, "node");
        synchronized (monitor) { graph.setNodeProperty(node, key, value); }
    }

    public void removeNodeProperty(String node, String key) {
        Objects.requireNonNull(node, "node");
        synchronized (monitor) { graph.removeNodeProperty(node, key); }
    }

    public Map<String, Object> edgeProperties(String leftNode, String rightNode) {
        requireEndpoints(leftNode, rightNode);
        synchronized (monitor) { return graph.edgeProperties(leftNode, rightNode); }
    }

    public void setEdgeProperty(String leftNode, String rightNode, String key, Object value) {
        requireEndpoints(leftNode, rightNode);
        if ("weight".equals(key)) {
            // Match Graph's missing-edge precedence without invoking client Number code under our lock.
            synchronized (monitor) {
                if (!graph.hasEdge(leftNode, rightNode)) throw new EdgeNotFoundError(leftNode, rightNode);
            }
            if (!(value instanceof Number number)) {
                throw new IllegalArgumentException("Edge property 'weight' must be numeric.");
            }
            double weight = number.doubleValue();
            validateWeight(weight);
            synchronized (monitor) {
                // A concurrent removal after the preflight wins at this operation's linearization point.
                graph.setEdgeProperty(leftNode, rightNode, key, weight);
            }
            return;
        }
        synchronized (monitor) { graph.setEdgeProperty(leftNode, rightNode, key, value); }
    }

    public void removeEdgeProperty(String leftNode, String rightNode, String key) {
        requireEndpoints(leftNode, rightNode);
        synchronized (monitor) { graph.removeEdgeProperty(leftNode, rightNode, key); }
    }

    /** A topology- and map-detached graph snapshot; property values remain shallow references. */
    public Graph snapshot() {
        synchronized (monitor) { return detachedCopy(); }
    }

    public List<String> breadthFirst(String startNode) {
        Graph copy = snapshot();
        return List.copyOf(Traversals.breadthFirst(copy, startNode));
    }

    public List<String> depthFirst(String startNode) {
        Graph copy = snapshot();
        return List.copyOf(Traversals.depthFirst(copy, startNode));
    }

    public List<Set<String>> connectedComponents() {
        Graph copy = snapshot();
        List<Set<String>> components = Traversals.connectedComponents(copy);
        return components.stream().map(component -> Collections.unmodifiableSet(component)).toList();
    }

    public boolean isConnected() {
        return Traversals.isConnected(snapshot());
    }

    public ShortestPathResult shortestPath(String startNode, String endNode) {
        return ShortestPaths.shortestPath(snapshot(), startNode, endNode);
    }

    public MinimumSpanningForestResult minimumSpanningForest() {
        return MinimumSpanningForest.compute(snapshot());
    }

    private Graph detachedCopy() {
        Graph copy = new Graph();
        graph.graphProperties().forEach(copy::setGraphProperty);
        for (String node : graph.nodes()) copy.addNode(node, graph.nodeProperties(node));
        for (Graph.WeightedEdge edge : graph.edges()) {
            Map<String, Object> properties = new LinkedHashMap<>(graph.edgeProperties(edge.leftNode(), edge.rightNode()));
            properties.remove("weight");
            copy.addEdge(edge.leftNode(), edge.rightNode(), edge.weight(), properties);
        }
        return copy;
    }

    private static Map<String, Object> copyInput(Map<String, Object> properties) {
        return properties == null ? null : new LinkedHashMap<>(properties);
    }

    private static void requireEndpoints(String leftNode, String rightNode) {
        Objects.requireNonNull(leftNode, "leftNode");
        Objects.requireNonNull(rightNode, "rightNode");
    }

    private static void validateWeight(double weight) {
        if (!Double.isFinite(weight) || weight < 0.0) {
            throw new IllegalArgumentException("Edge weight must be finite and nonnegative.");
        }
    }
}
