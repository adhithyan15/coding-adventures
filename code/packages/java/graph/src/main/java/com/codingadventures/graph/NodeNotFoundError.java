package com.codingadventures.graph;

import java.io.Serial;

public final class NodeNotFoundError extends RuntimeException {
    @Serial private static final long serialVersionUID = 1L;
    public NodeNotFoundError(String node) {
        super("Node not found: \"" + node + "\"");
    }
}
