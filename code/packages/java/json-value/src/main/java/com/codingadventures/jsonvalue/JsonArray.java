package com.codingadventures.jsonvalue;

import java.util.List;
import java.util.Objects;

/**
 * A JSON array: an ordered sequence of values.
 *
 * <p>The list is copied on construction ({@link List#copyOf} also rejects
 * null elements) and exposed read-only, so a {@code JsonArray} is immutable.
 *
 * @param elements the elements in order (unmodifiable)
 */
public record JsonArray(List<JsonValue> elements) implements JsonValue {

    /** Copies and freezes the list. */
    public JsonArray {
        Objects.requireNonNull(elements, "elements");
        elements = List.copyOf(elements);
    }

    /** The empty array {@code []}. */
    public static JsonArray empty() {
        return new JsonArray(List.of());
    }
}
