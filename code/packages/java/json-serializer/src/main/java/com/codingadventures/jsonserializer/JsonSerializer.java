package com.codingadventures.jsonserializer;

import com.codingadventures.jsonvalue.JsonArray;
import com.codingadventures.jsonvalue.JsonBool;
import com.codingadventures.jsonvalue.JsonNull;
import com.codingadventures.jsonvalue.JsonNumber;
import com.codingadventures.jsonvalue.JsonObject;
import com.codingadventures.jsonvalue.JsonString;
import com.codingadventures.jsonvalue.JsonValue;
import com.codingadventures.jsonvalue.JsonValues;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.Map;

/**
 * JsonSerializer - writes {@link JsonValue} trees (or plain Java objects) as
 * JSON text (D20, "json-serializer").
 *
 * <p>Two styles are offered:
 *
 * <pre>
 *   compact   {"name":"Alice","tags":[1,2]}
 *
 *   pretty    {
 *               "name": "Alice",
 *               "tags": [
 *                 1,
 *                 2
 *               ]
 *             }
 * </pre>
 *
 * <p>Compact output has no whitespace at all and is meant for the wire. Pretty
 * output is shaped by a {@link SerializerConfig}. Empty containers are always
 * written as {@code []} and {@code {}}, never split across lines.
 *
 * <h2>Strings</h2>
 *
 * Per RFC 8259 the quote and the backslash must be escaped, and so must every
 * control character U+0000 to U+001F. The common ones have short forms
 * ({@code \b \f \n \r \t}); the rest become {@code \}{@code u00XX}. The forward slash is
 * not escaped. Everything else, including non-BMP characters (surrogate pairs),
 * is written as is. A lone, unpaired surrogate cannot be encoded in UTF-8, so
 * it is written as a {@code \}{@code uXXXX} escape to keep the output well-formed.
 *
 * <h2>Numbers</h2>
 *
 * Integers print as their digits. Decimals print the shortest text that reads
 * back as the same double ({@code 3.14}, {@code 1.0}, {@code 1.0e10}), so a
 * decimal always keeps a {@code .} or exponent and parses back as a decimal.
 * {@code NaN} and the infinities have no JSON spelling and raise
 * {@link JsonSerializerError}.
 */
public final class JsonSerializer {

    private JsonSerializer() {}

    // ------------------------------------------------------------------
    // Public API
    // ------------------------------------------------------------------

    /**
     * Serializes to compact JSON.
     *
     * @throws JsonSerializerError for NaN/infinite numbers or absurd nesting
     */
    public static String serialize(JsonValue value) {
        StringBuilder out = new StringBuilder();
        try {
            writeCompact(value, out);
        } catch (StackOverflowError e) {
            throw new JsonSerializerError("JSON nesting is too deep to serialize", e);
        }
        return out.toString();
    }

    /** Serializes to pretty JSON with the default {@link SerializerConfig}. */
    public static String serializePretty(JsonValue value) {
        return serializePretty(value, SerializerConfig.defaults());
    }

    /**
     * Serializes to pretty JSON.
     *
     * @param config formatting options; {@code null} means the defaults
     * @throws JsonSerializerError for NaN/infinite numbers or absurd nesting
     */
    public static String serializePretty(JsonValue value, SerializerConfig config) {
        SerializerConfig cfg = config == null ? SerializerConfig.defaults() : config;
        StringBuilder out = new StringBuilder();
        try {
            writePretty(value, cfg, 0, out);
        } catch (StackOverflowError e) {
            throw new JsonSerializerError("JSON nesting is too deep to serialize", e);
        }
        if (cfg.trailingNewline()) {
            out.append('\n');
        }
        return out.toString();
    }

    /**
     * Converts native Java objects to compact JSON; equivalent to
     * {@code serialize(JsonValues.fromNative(value))}.
     *
     * @throws com.codingadventures.jsonvalue.JsonValueError if the object has no JSON form
     */
    public static String stringify(Object value) {
        return serialize(JsonValues.fromNative(value));
    }

    /** Converts native Java objects to pretty JSON with the default config. */
    public static String stringifyPretty(Object value) {
        return serializePretty(JsonValues.fromNative(value));
    }

    /** Converts native Java objects to pretty JSON with the given config. */
    public static String stringifyPretty(Object value, SerializerConfig config) {
        return serializePretty(JsonValues.fromNative(value), config);
    }

    // ------------------------------------------------------------------
    // Compact
    // ------------------------------------------------------------------

    private static void writeCompact(JsonValue value, StringBuilder out) {
        switch (value) {
            case JsonNull ignored -> out.append("null");
            case JsonBool b -> out.append(b.value() ? "true" : "false");
            case JsonNumber n -> writeNumber(n, out);
            case JsonString s -> writeString(s.value(), out);
            case JsonArray a -> {
                out.append('[');
                boolean first = true;
                for (JsonValue element : a.elements()) {
                    if (!first) {
                        out.append(',');
                    }
                    first = false;
                    writeCompact(element, out);
                }
                out.append(']');
            }
            case JsonObject o -> {
                out.append('{');
                boolean first = true;
                for (Map.Entry<String, JsonValue> e : o.pairs().entrySet()) {
                    if (!first) {
                        out.append(',');
                    }
                    first = false;
                    writeString(e.getKey(), out);
                    out.append(':');
                    writeCompact(e.getValue(), out);
                }
                out.append('}');
            }
        }
    }

    // ------------------------------------------------------------------
    // Pretty
    // ------------------------------------------------------------------

    private static void writePretty(JsonValue value, SerializerConfig cfg, int depth, StringBuilder out) {
        switch (value) {
            case JsonArray a when !a.elements().isEmpty() -> {
                out.append("[\n");
                boolean first = true;
                for (JsonValue element : a.elements()) {
                    if (!first) {
                        out.append(",\n");
                    }
                    first = false;
                    indent(out, cfg, depth + 1);
                    writePretty(element, cfg, depth + 1, out);
                }
                out.append('\n');
                indent(out, cfg, depth);
                out.append(']');
            }
            case JsonObject o when !o.pairs().isEmpty() -> {
                out.append("{\n");
                List<String> keys = new ArrayList<>(o.pairs().keySet());
                if (cfg.sortKeys()) {
                    Collections.sort(keys);
                }
                boolean first = true;
                for (String key : keys) {
                    if (!first) {
                        out.append(",\n");
                    }
                    first = false;
                    indent(out, cfg, depth + 1);
                    writeString(key, out);
                    out.append(": ");
                    writePretty(o.pairs().get(key), cfg, depth + 1, out);
                }
                out.append('\n');
                indent(out, cfg, depth);
                out.append('}');
            }
            // Scalars and empty containers have no inner structure to indent,
            // so the compact writer renders them identically.
            default -> writeCompact(value, out);
        }
    }

    private static void indent(StringBuilder out, SerializerConfig cfg, int depth) {
        for (int i = depth * cfg.indentSize(); i > 0; i--) {
            out.append(cfg.indentChar());
        }
    }

    // ------------------------------------------------------------------
    // Leaves
    // ------------------------------------------------------------------

    private static void writeNumber(JsonNumber n, StringBuilder out) {
        if (n.isInteger()) {
            out.append(n.value().toString());
            return;
        }
        double d = n.doubleValue();
        if (!Double.isFinite(d)) {
            throw new JsonSerializerError("Cannot serialize Infinity/NaN");
        }
        // Double.toString gives the shortest round-tripping digits, e.g.
        // "3.14", "1.0", "1.0E10", "-0.0". Everything it prints is valid JSON
        // except that exponents use an upper-case E; lower-case it for
        // consistency with other languages' serializers.
        out.append(Double.toString(d).replace('E', 'e'));
    }

    private static final char[] HEX = "0123456789abcdef".toCharArray();

    private static void writeString(String s, StringBuilder out) {
        out.append('"');
        int n = s.length();
        for (int i = 0; i < n; i++) {
            char c = s.charAt(i);
            switch (c) {
                case '"' -> out.append("\\\"");
                case '\\' -> out.append("\\\\");
                case '\b' -> out.append("\\b");
                case '\f' -> out.append("\\f");
                case '\n' -> out.append("\\n");
                case '\r' -> out.append("\\r");
                case '\t' -> out.append("\\t");
                default -> {
                    if (c < 0x20) {
                        appendUnicodeEscape(c, out);
                    } else if (Character.isHighSurrogate(c)
                            && i + 1 < n && Character.isLowSurrogate(s.charAt(i + 1))) {
                        out.append(c).append(s.charAt(++i)); // a valid pair passes through untouched
                    } else if (Character.isSurrogate(c)) {
                        appendUnicodeEscape(c, out); // unpaired: not encodable, so escape it
                    } else {
                        out.append(c);
                    }
                }
            }
        }
        out.append('"');
    }

    private static void appendUnicodeEscape(char c, StringBuilder out) {
        out.append("\\u")
                .append(HEX[(c >> 12) & 0xF])
                .append(HEX[(c >> 8) & 0xF])
                .append(HEX[(c >> 4) & 0xF])
                .append(HEX[c & 0xF]);
    }
}
