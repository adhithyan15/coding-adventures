package com.codingadventures.graph;

import java.util.List;

/**
 * The narrow source contract for algorithms that need an undirected weighted
 * edge snapshot. Implementations return each simple edge once, with canonical
 * endpoints, and include every vertex in {@link #nodes()}.
 */
public interface UndirectedWeightedGraph extends WeightedGraph {
    /** Returns an immutable snapshot of every vertex, including isolates. */
    @Override
    List<String> nodes();

    /** Returns each undirected edge once, with endpoints in canonical order. */
    List<Graph.WeightedEdge> edges();
}
