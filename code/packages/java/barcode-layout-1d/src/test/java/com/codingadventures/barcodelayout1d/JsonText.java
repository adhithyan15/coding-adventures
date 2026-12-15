package com.codingadventures.barcodelayout1d;

import java.util.List;
import java.util.Map;

/**
 * Serializes a native projection (nested maps, lists, strings, numbers,
 * booleans and null) to compact JSON text, so a test can re-parse it with the
 * in-repo json-value package ({@link Node#parse(String)}) and compare it with
 * a fixture, or scan the text for leaked payload.
 */
final class JsonText {
    private JsonText() {}

    static String toJson(Object value) {
        StringBuilder out = new StringBuilder();
        append(out, value);
        return out.toString();
    }

    private static void append(StringBuilder out, Object value) {
        switch (value) {
            case null -> out.append("null");
            case String text -> {
                out.append('"');
                for (int index = 0; index < text.length(); index++) {
                    char c = text.charAt(index);
                    if (c == '"' || c == '\\') {
                        out.append('\\').append(c);
                    } else if (c == '\b') {
                        out.append("\\b");
                    } else if (c == '\f') {
                        out.append("\\f");
                    } else if (c == '\n') {
                        out.append("\\n");
                    } else if (c == '\r') {
                        out.append("\\r");
                    } else if (c == '\t') {
                        out.append("\\t");
                    } else if (c < 0x20) {
                        out.append(String.format("\\u%04X", (int) c));
                    } else {
                        out.append(c);
                    }
                }
                out.append('"');
            }
            case Map<?, ?> map -> {
                out.append('{');
                boolean first = true;
                for (Map.Entry<?, ?> entry : map.entrySet()) {
                    if (!first) {
                        out.append(',');
                    }
                    first = false;
                    append(out, String.valueOf(entry.getKey()));
                    out.append(':');
                    append(out, entry.getValue());
                }
                out.append('}');
            }
            case List<?> list -> {
                out.append('[');
                for (int index = 0; index < list.size(); index++) {
                    if (index > 0) {
                        out.append(',');
                    }
                    append(out, list.get(index));
                }
                out.append(']');
            }
            case Number number -> out.append(number);
            case Boolean bool -> out.append(bool);
            default -> throw new IllegalArgumentException("unsupported JSON value: " + value.getClass());
        }
    }
}
