package com.codingadventures.barcodelayout1d;

import com.codingadventures.jsonvalue.JsonArray;
import com.codingadventures.jsonvalue.JsonBool;
import com.codingadventures.jsonvalue.JsonNull;
import com.codingadventures.jsonvalue.JsonNumber;
import com.codingadventures.jsonvalue.JsonObject;
import com.codingadventures.jsonvalue.JsonString;
import com.codingadventures.jsonvalue.JsonValue;
import com.codingadventures.jsonvalue.JsonValues;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Iterator;
import java.util.List;
import java.util.Map;

/**
 * A read-only cursor over a JSON fixture decoded by the in-repo json-value
 * package, so the tests need no third-party JSON library.
 *
 * <p>A missing key or out-of-range index yields an "absent" node
 * (value == null) whose scalar accessors return neutral defaults, so chained
 * {@code path(...)} calls never fail midway. Use {@link #has(String)} or
 * {@link #isMissing()} to tell absent from present. Iterating an array node
 * yields its elements; iterating an object node yields its values.
 */
final class Node implements Iterable<Node> {
    private final JsonValue value;

    private Node(JsonValue value) {
        this.value = value;
    }

    /** Reads and decodes the JSON document at {@code path}. */
    static Node read(Path path) throws IOException {
        return parse(Files.readString(path));
    }

    /** Wraps a native value (maps, lists, strings, numbers, booleans, null) as a node. */
    static Node fromNative(Object nativeValue) {
        return new Node(JsonValues.fromNative(nativeValue));
    }

    /** Decodes JSON text. */
    static Node parse(String text) {
        return new Node(JsonValues.parse(text));
    }

    /** The child under {@code key}, or an absent node. */
    Node path(String key) {
        return value instanceof JsonObject object ? new Node(object.get(key)) : new Node(null);
    }

    /** The element at {@code index}, or an absent node. */
    Node path(int index) {
        return value instanceof JsonArray array && index >= 0 && index < array.elements().size()
                ? new Node(array.elements().get(index))
                : new Node(null);
    }

    /** Like {@link #path(String)} but {@code null} instead of an absent node. */
    Node get(String key) {
        Node node = path(key);
        return node.isMissing() ? null : node;
    }

    /** Like {@link #path(int)} but {@code null} instead of an absent node. */
    Node get(int index) {
        Node node = path(index);
        return node.isMissing() ? null : node;
    }

    /** The child under {@code key}; throws if there is none. */
    Node required(String key) {
        Node node = get(key);
        if (node == null) {
            throw new IllegalArgumentException("missing required property: " + key);
        }
        return node;
    }

    /** Follows a JSON pointer such as {@code /expected/error_id}; absent when it does not resolve. */
    Node at(String pointer) {
        Node node = this;
        for (String part : pointer.split("/")) {
            if (part.isEmpty()) {
                continue;
            }
            String key = part.replace("~1", "/").replace("~0", "~");
            node = node.isArray() && key.chars().allMatch(Character::isDigit)
                    ? node.path(Integer.parseInt(key))
                    : node.path(key);
        }
        return node;
    }

    boolean has(String key) {
        return value instanceof JsonObject object && object.pairs().containsKey(key);
    }

    boolean isMissingNode() {
        return isMissing();
    }

    boolean isMissing() {
        return value == null;
    }

    boolean isNull() {
        return value instanceof JsonNull;
    }

    boolean isArray() {
        return value instanceof JsonArray;
    }

    boolean isContainerNode() {
        return isArray() || isObject();
    }

    boolean isObject() {
        return value instanceof JsonObject;
    }

    boolean isTextual() {
        return value instanceof JsonString;
    }

    boolean isNumber() {
        return value instanceof JsonNumber;
    }

    boolean isBoolean() {
        return value instanceof JsonBool;
    }

    /** Array length, object member count, otherwise 0. */
    int size() {
        if (value instanceof JsonArray array) {
            return array.elements().size();
        }
        if (value instanceof JsonObject object) {
            return object.pairs().size();
        }
        return 0;
    }

    /** True for an empty array/object or any scalar. */
    boolean isEmpty() {
        return size() == 0;
    }

    /** Member names of an object node, in document order. */
    List<String> fieldNames() {
        return value instanceof JsonObject object ? new ArrayList<>(object.pairs().keySet()) : List.of();
    }

    /** Scalar text; {@code ""} for an absent node, {@code "null"} for JSON null. */
    String asText() {
        return switch (value) {
            case null -> "";
            case JsonNull ignored -> "null";
            case JsonString string -> string.value();
            case JsonNumber number -> number.value().toString();
            case JsonBool bool -> Boolean.toString(bool.value());
            default -> value.toString();
        };
    }

    /** Scalar text, or {@code fallback} when the node is absent or JSON null. */
    String asText(String fallback) {
        return value == null || value instanceof JsonNull ? fallback : asText();
    }

    /** The string value of a textual node, otherwise {@code null}. */
    String textValue() {
        return value instanceof JsonString string ? string.value() : null;
    }

    long asLong() {
        return switch (value) {
            case JsonNumber number -> number.value().longValue();
            case JsonString string -> parseLong(string.value());
            case null, default -> 0L;
        };
    }

    /** Numeric value (or numeric text), or {@code fallback} when absent or not numeric. */
    int asInt(int fallback) {
        return switch (value) {
            case JsonNumber number -> number.value().intValue();
            case JsonString string -> (int) parseLong(string.value(), fallback);
            case null, default -> fallback;
        };
    }

    int asInt() {
        return (int) asLong();
    }

    double asDouble() {
        return switch (value) {
            case JsonNumber number -> number.doubleValue();
            case JsonString string -> parseDouble(string.value());
            case null, default -> 0.0;
        };
    }

    boolean asBoolean(boolean fallback) {
        return switch (value) {
            case JsonBool bool -> bool.value();
            case JsonString string -> string.value().equals("true") || (!string.value().equals("false") && fallback);
            case null, default -> fallback;
        };
    }

    boolean asBoolean() {
        return value instanceof JsonBool bool ? bool.value() : value instanceof JsonString string && string.value().equals("true");
    }

    int intValue() {
        return asInt();
    }

    long longValue() {
        return asLong();
    }

    double doubleValue() {
        return asDouble();
    }

    /** The elements of an array node, or the values of an object node. */
    Iterator<Node> elements() {
        return iterator();
    }

    /** The members of an object node, in document order. */
    Iterator<Map.Entry<String, Node>> fields() {
        List<Map.Entry<String, Node>> members = new ArrayList<>();
        if (value instanceof JsonObject object) {
            for (Map.Entry<String, JsonValue> entry : object.pairs().entrySet()) {
                members.add(Map.entry(entry.getKey(), new Node(entry.getValue())));
            }
        }
        return members.iterator();
    }

    @Override
    public Iterator<Node> iterator() {
        List<Node> children = new ArrayList<>();
        if (value instanceof JsonArray array) {
            for (JsonValue element : array.elements()) {
                children.add(new Node(element));
            }
        } else if (value instanceof JsonObject object) {
            for (Map.Entry<String, JsonValue> entry : object.pairs().entrySet()) {
                children.add(new Node(entry.getValue()));
            }
        }
        return children.iterator();
    }

    @Override
    public boolean equals(Object other) {
        return other instanceof Node node && java.util.Objects.equals(value, node.value);
    }

    @Override
    public int hashCode() {
        return java.util.Objects.hashCode(value);
    }

    @Override
    public String toString() {
        return String.valueOf(value);
    }

    private static long parseLong(String text) {
        return parseLong(text, 0L);
    }

    private static long parseLong(String text, long fallback) {
        try {
            return Long.parseLong(text.trim());
        } catch (NumberFormatException e) {
            return fallback;
        }
    }

    private static double parseDouble(String text) {
        try {
            return Double.parseDouble(text.trim());
        } catch (NumberFormatException e) {
            return 0.0;
        }
    }
}
