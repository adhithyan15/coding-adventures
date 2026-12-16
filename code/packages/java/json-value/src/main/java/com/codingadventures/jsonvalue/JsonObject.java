package com.codingadventures.jsonvalue;

import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.Objects;

/**
 * A JSON object: a collection of name/value pairs that remembers the order in
 * which the names were first inserted.
 *
 * <p>RFC 8259 calls objects "unordered", but humans and diffs care about
 * order, and a parse-then-serialize round trip should not shuffle a
 * document. So the pairs live in a {@link LinkedHashMap}.
 *
 * <p>The record copies the map it is given and exposes it read-only, so a
 * {@code JsonObject} can never change after construction. Keys and values
 * must be non-null (JSON null is the {@link JsonNull} value, not Java
 * {@code null}).
 *
 * <p>If the same key appears twice in a source document the later value wins,
 * but the key keeps the position of its first appearance. (RFC 8259 leaves
 * duplicate names to the implementation; this is what most parsers do.)
 *
 * @param pairs the name/value pairs in insertion order (unmodifiable)
 */
public record JsonObject(Map<String, JsonValue> pairs) implements JsonValue {

    /** Copies and freezes the map, rejecting null keys or values. */
    public JsonObject {
        Objects.requireNonNull(pairs, "pairs");
        Map<String, JsonValue> copy = new LinkedHashMap<>();
        for (Map.Entry<String, JsonValue> e : pairs.entrySet()) {
            copy.put(
                    Objects.requireNonNull(e.getKey(), "JSON object key"),
                    Objects.requireNonNull(e.getValue(), "JSON object value"));
        }
        pairs = Collections.unmodifiableMap(copy);
    }

    /** The empty object {@code {}}. */
    public static JsonObject empty() {
        return new JsonObject(Map.of());
    }

    /** Returns the value for {@code key}, or {@code null} if the key is absent. */
    public JsonValue get(String key) {
        return pairs.get(key);
    }
}
