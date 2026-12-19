package com.codingadventures.jsonvalue;

import java.util.Objects;

/**
 * A JSON string.
 *
 * <p>{@code value} is the <em>decoded</em> text: the two source characters
 * {@code \} and {@code n} have already become a real newline, and the
 * surrounding quotes are gone. Escaping is the serializer's job.
 *
 * @param value the decoded text
 */
public record JsonString(String value) implements JsonValue {

    /** Rejects null (JSON null is {@link JsonNull}). */
    public JsonString {
        Objects.requireNonNull(value, "value");
    }
}
