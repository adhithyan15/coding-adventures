package com.codingadventures.graph;

import java.io.Serial;

public final class EdgeNotFoundError extends RuntimeException {
    @Serial private static final long serialVersionUID = 1L;
    public EdgeNotFoundError(String leftNode, String rightNode) {
        super("Edge not found: \"" + leftNode + "\" -- \"" + rightNode + "\"");
    }
}
