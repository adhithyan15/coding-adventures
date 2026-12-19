package com.codingadventures.jsonserializer;

/**
 * Thrown when a value cannot be written as JSON: a {@code NaN} or infinite
 * number, a bad {@link SerializerConfig}, or nesting too deep to render.
 */
public class JsonSerializerError extends RuntimeException {
    private static final long serialVersionUID = 1L;

    /** Creates an error with a message. */
    public JsonSerializerError(String message) {
        super(message);
    }

    /** Creates an error with a message and the underlying cause. */
    public JsonSerializerError(String message, Throwable cause) {
        super(message, cause);
    }
}
