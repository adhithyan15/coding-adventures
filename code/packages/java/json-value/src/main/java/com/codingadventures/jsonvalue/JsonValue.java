package com.codingadventures.jsonvalue;

/**
 * JsonValue - a typed representation of one JSON value.
 *
 * <h2>Why a typed tree?</h2>
 *
 * <p>The parser produces a generic syntax tree: it knows that there was a
 * {@code pair} containing a {@code STRING} and a {@code value}, but not what
 * any of that <em>means</em>. A {@code JsonValue} is the meaning. JSON has
 * exactly six kinds of value (RFC 8259), so this interface has exactly six
 * implementations:
 *
 * <pre>
 *   JSON text        Java type
 *   ---------------  -------------------------------------------
 *   {"k": 1}         {@link JsonObject}   ordered key/value pairs
 *   [1, 2]           {@link JsonArray}    ordered elements
 *   "text"           {@link JsonString}   a String
 *   42, 3.14, 1e9    {@link JsonNumber}   integer or decimal
 *   true / false     {@link JsonBool}     a boolean
 *   null             {@link JsonNull}     the single null value
 * </pre>
 *
 * <h2>Sealed</h2>
 *
 * <p>The interface is {@code sealed}: the six records below are the only
 * implementations that can ever exist. The payoff is that a {@code switch}
 * over a {@code JsonValue} needs no {@code default} branch, and the compiler
 * will complain if a case is forgotten:
 *
 * <pre>{@code
 * String kind = switch (value) {
 *     case JsonObject o -> "object with " + o.pairs().size() + " keys";
 *     case JsonArray a  -> "array of " + a.elements().size();
 *     case JsonString s -> "string " + s.value();
 *     case JsonNumber n -> n.isInteger() ? "integer" : "decimal";
 *     case JsonBool b   -> "boolean";
 *     case JsonNull n   -> "null";
 * };
 * }</pre>
 *
 * <p>All implementations are immutable records: two values with the same
 * content are {@code equals}, and a value can be shared freely between
 * threads.
 */
public sealed interface JsonValue
        permits JsonObject, JsonArray, JsonString, JsonNumber, JsonBool, JsonNull {}
