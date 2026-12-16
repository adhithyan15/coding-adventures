package com.codingadventures.jsonvalue;

/**
 * Thrown when text is not valid JSON, an AST has an unexpected shape, or a
 * native Java value cannot be represented as JSON.
 *
 * <p>It is unchecked: callers that hold JSON text from an untrusted source
 * catch it at the boundary; everyone else lets it propagate.
 */
public class JsonValueError extends RuntimeException {
    private static final long serialVersionUID = 1L;

    /** Creates an error with a message. */
    public JsonValueError(String message) {
        super(message);
    }

    /** Creates an error with a message and the underlying cause. */
    public JsonValueError(String message, Throwable cause) {
        super(message, cause);
    }
}
