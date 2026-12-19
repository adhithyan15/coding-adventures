package com.codingadventures.jsonvalue;

/**
 * The JSON {@code null} value. It carries no data; every instance is equal to
 * every other.
 */
public record JsonNull() implements JsonValue {

    /** The shared instance. */
    public static final JsonNull INSTANCE = new JsonNull();
}
