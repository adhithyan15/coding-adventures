package com.codingadventures.graph;

import java.util.List;
import java.util.OptionalDouble;

/** Immutable minimum-spanning-forest edges and aggregate information. */
public record MinimumSpanningForestResult(
        List<Graph.WeightedEdge> edges,
        int componentCount,
        SumStatus sumStatus,
        OptionalDouble totalWeight) {

    public enum SumStatus { FINITE, OVERFLOW }

    public MinimumSpanningForestResult {
        edges = List.copyOf(edges);
        if (componentCount < 0) throw new IllegalArgumentException("Component count cannot be negative.");
        if (sumStatus == null || totalWeight == null) throw new NullPointerException("sum status and total weight are required");
        if ((sumStatus == SumStatus.FINITE) != totalWeight.isPresent()) {
            throw new IllegalArgumentException("Finite sums must be present and overflow sums must be absent.");
        }
        if (totalWeight.isPresent() && !Double.isFinite(totalWeight.getAsDouble())) {
            throw new IllegalArgumentException("A present total weight must be finite.");
        }
    }
}
