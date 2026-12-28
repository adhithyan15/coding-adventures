package com.codingadventures.graph;

import java.util.List;
import java.util.OptionalDouble;

/** Outcome of a shortest path query. A finite distance may equal {@link Double#MAX_VALUE}. */
public record ShortestPathResult(Status status, List<String> path, OptionalDouble distance) {
    public enum Status { FINITE, DISCONNECTED, OVERFLOW }

    public ShortestPathResult {
        path = List.copyOf(path);
        if (status == null || distance == null) {
            throw new NullPointerException("status and distance are required");
        }
        if ((status == Status.FINITE) != distance.isPresent()) {
            throw new IllegalArgumentException("Only finite results have a distance");
        }
        if (status == Status.FINITE && (path.isEmpty() || !Double.isFinite(distance.getAsDouble())
                || distance.getAsDouble() < 0.0)) {
            throw new IllegalArgumentException("Finite results need a path and finite nonnegative distance");
        }
        if (status != Status.FINITE && !path.isEmpty()) {
            throw new IllegalArgumentException("Non-finite results have no path");
        }
    }

    public static ShortestPathResult finite(List<String> path, double distance) {
        return new ShortestPathResult(Status.FINITE, path, OptionalDouble.of(distance));
    }

    public static ShortestPathResult disconnected() {
        return new ShortestPathResult(Status.DISCONNECTED, List.of(), OptionalDouble.empty());
    }

    public static ShortestPathResult overflow() {
        return new ShortestPathResult(Status.OVERFLOW, List.of(), OptionalDouble.empty());
    }
}
