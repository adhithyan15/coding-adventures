package com.codingadventures.graph;

import java.util.List;
import java.util.Map;
import java.util.Set;

/**
 * An opt-in synchronized owner of an undirected {@link Graph}.
 *
 * <p>One call observes or publishes one graph version. A copied handle shares
 * this object's private state; a snapshot is instead an independent ordinary
 * Graph. Every write copies the graph, mutates that candidate, and publishes
 * it only after success. Writes and snapshots copy O(V+E+P), where P counts
 * outer property entries and nested frozen values are shared, but give a simple
 * exception boundary without changing Graph's sequential API.
 *
 * <p>Property containers are frozen before the monitor is entered. In
 * particular, a caller's Map iterator cannot run while another handle is
 * blocked on this owner. The caller must not mutate input collections while
 * they are being frozen.
 */
public final class ConcurrentGraph {
    private static final class State {
        private Graph graph = new Graph();
    }

    private final State state;

    public ConcurrentGraph() {
        this(new State());
    }

    private ConcurrentGraph(State state) {
        this.state = state;
    }

    /** Return another handle to the same synchronized graph, not a snapshot. */
    public ConcurrentGraph copyHandle() {
        return new ConcurrentGraph(state);
    }

    /** Return a detached mutable Graph with only recursively immutable values. */
    public Graph snapshot() {
        synchronized (state) {
            return copyGraph(state.graph);
        }
    }

    private static Graph copyGraph(Graph source) {
        Graph result = new Graph();
        for (Map.Entry<String, Object> property : source.graphProperties().entrySet()) {
            result.setGraphProperty(property.getKey(), property.getValue());
        }
        for (String node : source.nodes()) {
            result.addNode(node, source.nodeProperties(node));
        }
        for (Graph.WeightedEdge edge : source.edges()) {
            result.addEdge(edge.leftNode(), edge.rightNode(), edge.weight(),
                    source.edgeProperties(edge.leftNode(), edge.rightNode()));
        }
        return result;
    }

    private static String label(String value) {
        if (value == null) {
            throw new IllegalArgumentException("Graph node label must not be null");
        }
        return value;
    }

    public int size() {
        synchronized (state) {
            return state.graph.size();
        }
    }

    public boolean hasNode(String node) {
        label(node);
        synchronized (state) {
            return state.graph.hasNode(node);
        }
    }

    public List<String> nodes() {
        synchronized (state) {
            return state.graph.nodes();
        }
    }

    public List<String> neighbors(String node) {
        label(node);
        synchronized (state) {
            return state.graph.neighbors(node);
        }
    }

    public void addNode(String node) {
        addNode(node, Map.of());
    }

    public void addNode(String node, Map<String, Object> properties) {
        label(node);
        Map<String, Object> frozen = FrozenPropertyValues.freezeProperties(properties);
        synchronized (state) {
            Graph candidate = copyGraph(state.graph);
            candidate.addNode(node, frozen);
            state.graph = candidate;
        }
    }

    public void removeNode(String node) {
        label(node);
        synchronized (state) {
            Graph candidate = copyGraph(state.graph);
            candidate.removeNode(node);
            state.graph = candidate;
        }
    }

    public boolean hasEdge(String leftNode, String rightNode) {
        label(leftNode);
        label(rightNode);
        synchronized (state) {
            return state.graph.hasEdge(leftNode, rightNode);
        }
    }

    public double edgeWeight(String leftNode, String rightNode) {
        label(leftNode);
        label(rightNode);
        synchronized (state) {
            return state.graph.edgeWeight(leftNode, rightNode);
        }
    }

    public List<Graph.WeightedEdge> edges() {
        synchronized (state) {
            return List.copyOf(state.graph.edges());
        }
    }

    public void addEdge(String leftNode, String rightNode) {
        addEdge(leftNode, rightNode, 1.0, Map.of());
    }

    public void addEdge(String leftNode, String rightNode, double weight) {
        addEdge(leftNode, rightNode, weight, Map.of());
    }

    public void addEdge(String leftNode, String rightNode, double weight, Map<String, Object> properties) {
        label(leftNode);
        label(rightNode);
        Map<String, Object> frozen = FrozenPropertyValues.freezeProperties(properties);
        synchronized (state) {
            Graph candidate = copyGraph(state.graph);
            candidate.addEdge(leftNode, rightNode, weight, frozen);
            state.graph = candidate;
        }
    }

    public void removeEdge(String leftNode, String rightNode) {
        label(leftNode);
        label(rightNode);
        synchronized (state) {
            Graph candidate = copyGraph(state.graph);
            candidate.removeEdge(leftNode, rightNode);
            state.graph = candidate;
        }
    }

    public Map<String, Object> graphProperties() {
        synchronized (state) {
            return state.graph.graphProperties();
        }
    }

    public void setGraphProperty(String key, Object value) {
        Object frozen = FrozenPropertyValues.freeze(value);
        synchronized (state) {
            Graph candidate = copyGraph(state.graph);
            candidate.setGraphProperty(key, frozen);
            state.graph = candidate;
        }
    }

    public void removeGraphProperty(String key) {
        synchronized (state) {
            Graph candidate = copyGraph(state.graph);
            candidate.removeGraphProperty(key);
            state.graph = candidate;
        }
    }

    public Map<String, Object> nodeProperties(String node) {
        label(node);
        synchronized (state) {
            return state.graph.nodeProperties(node);
        }
    }

    public void setNodeProperty(String node, String key, Object value) {
        label(node);
        Object frozen = FrozenPropertyValues.freeze(value);
        synchronized (state) {
            Graph candidate = copyGraph(state.graph);
            candidate.setNodeProperty(node, key, frozen);
            state.graph = candidate;
        }
    }

    public void removeNodeProperty(String node, String key) {
        label(node);
        synchronized (state) {
            Graph candidate = copyGraph(state.graph);
            candidate.removeNodeProperty(node, key);
            state.graph = candidate;
        }
    }

    public Map<String, Object> edgeProperties(String leftNode, String rightNode) {
        label(leftNode);
        label(rightNode);
        synchronized (state) {
            return state.graph.edgeProperties(leftNode, rightNode);
        }
    }

    public void setEdgeProperty(String leftNode, String rightNode, String key, Object value) {
        label(leftNode);
        label(rightNode);
        Object frozen = FrozenPropertyValues.freeze(value);
        if ("weight".equals(key)) {
            if (!(frozen instanceof Number number)) {
                throw new IllegalArgumentException("Edge property 'weight' must be numeric.");
            }
            // Pass a built-in Double: Graph will call doubleValue under the
            // monitor, so custom Number code must never arrive there.
            frozen = number.doubleValue();
        }
        synchronized (state) {
            Graph candidate = copyGraph(state.graph);
            candidate.setEdgeProperty(leftNode, rightNode, key, frozen);
            state.graph = candidate;
        }
    }

    public void removeEdgeProperty(String leftNode, String rightNode, String key) {
        label(leftNode);
        label(rightNode);
        synchronized (state) {
            Graph candidate = copyGraph(state.graph);
            candidate.removeEdgeProperty(leftNode, rightNode, key);
            state.graph = candidate;
        }
    }

    public List<String> breadthFirst(String startNode) {
        label(startNode);
        return snapshot().breadthFirst(startNode);
    }

    public List<String> depthFirst(String startNode) {
        label(startNode);
        return snapshot().depthFirst(startNode);
    }

    public List<Set<String>> connectedComponents() {
        return snapshot().connectedComponents();
    }

    public boolean isConnected() {
        return snapshot().isConnected();
    }

    /** Fixed test probe: the temporary candidate changes, then fails before publication. */
    void failAfterCandidateMutationForTest() {
        synchronized (state) {
            Graph candidate = copyGraph(state.graph);
            candidate.setGraphProperty("\0test-probe", "candidate-only");
            throw new IllegalStateException("forced pre-swap failure");
        }
    }
}
