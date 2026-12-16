package com.codingadventures.jsonvalue;

/**
 * A JSON boolean ({@code true} or {@code false}).
 *
 * @param value the boolean
 */
public record JsonBool(boolean value) implements JsonValue {

    /** The JSON value {@code true}. */
    public static final JsonBool TRUE = new JsonBool(true);

    /** The JSON value {@code false}. */
    public static final JsonBool FALSE = new JsonBool(false);
}
