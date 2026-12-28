package com.codingadventures.graph;

/** A traversal graph with finite, nonnegative edge weights. */
public interface WeightedGraph extends TraversalGraph {
    double edgeWeight(String leftNode, String rightNode);
}
