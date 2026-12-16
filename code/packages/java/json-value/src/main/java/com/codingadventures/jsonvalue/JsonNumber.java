package com.codingadventures.jsonvalue;

import java.math.BigDecimal;
import java.math.BigInteger;
import java.util.Objects;

/**
 * A JSON number, remembering whether it is an <em>integer</em> or a
 * <em>decimal</em>.
 *
 * <p>JSON itself has only "number", but programs care about the difference
 * between {@code 42} and {@code 42.0}. D20 therefore keys the distinction off
 * the source text:
 *
 * <pre>
 *   text     contains '.', 'e' or 'E'?   stored as
 *   -------  --------------------------  ------------------------------
 *   42       no                          integer ({@link Long}, or {@link BigInteger} if too big)
 *   -17      no                          integer
 *   3.14     yes                         decimal ({@link Double})
 *   1e10     yes                         decimal
 * </pre>
 *
 * <p>The payload is held as a {@link Number} that is always normalised to one
 * of exactly three classes: {@code Long} and {@code BigInteger} for integers
 * (a {@code BigInteger} only when the magnitude does not fit in a {@code long},
 * so equal integers are always equal records), and {@code Double} for
 * decimals. An integer and a decimal with the same numeric value are
 * deliberately <em>not</em> equal: {@code 1 != 1.0}.
 *
 * <p>Note that construction accepts {@code NaN} and the infinities (they are
 * perfectly good Java doubles); they simply cannot be written as JSON, and the
 * serializer refuses them.
 *
 * @param value a {@code Long}, {@code BigInteger} or {@code Double} (other
 *     integral and floating types are converted on construction)
 */
public record JsonNumber(Number value) implements JsonValue {

    /**
     * Normalises the payload.
     *
     * @throws IllegalArgumentException for number types that are neither
     *     integral nor floating-point
     */
    public JsonNumber {
        Objects.requireNonNull(value, "value");
        if (value instanceof Long) {
            // already canonical
        } else if (value instanceof Integer || value instanceof Short || value instanceof Byte) {
            value = value.longValue();
        } else if (value instanceof BigInteger big) {
            // Canonical form: Long whenever it fits, so that equal integers
            // compare equal regardless of how they were constructed.
            value = big.bitLength() < 64 ? (Number) big.longValue() : big;
        } else if (value instanceof Double) {
            // already canonical
        } else if (value instanceof Float f) {
            // Go through the shortest decimal text so 0.1f becomes 0.1, not
            // 0.10000000149011612.
            value = Double.isFinite(f) ? Double.parseDouble(f.toString()) : (double) f;
        } else if (value instanceof BigDecimal d) {
            value = d.doubleValue();
        } else {
            throw new IllegalArgumentException(
                    "unsupported number type: " + value.getClass().getName());
        }
    }

    /** An integer-valued JSON number. */
    public static JsonNumber of(long value) {
        return new JsonNumber(value);
    }

    /** An arbitrary-precision integer-valued JSON number. */
    public static JsonNumber of(BigInteger value) {
        return new JsonNumber(value);
    }

    /** A decimal JSON number (the result is a decimal even for {@code 1.0}). */
    public static JsonNumber of(double value) {
        return new JsonNumber(value);
    }

    /** True if this number is an integer ({@code Long} or {@code BigInteger}). */
    public boolean isInteger() {
        return !(value instanceof Double);
    }

    /** True if this number is a decimal ({@code Double}). */
    public boolean isDecimal() {
        return value instanceof Double;
    }

    /** True unless this is a {@code NaN} or infinite decimal. */
    public boolean isFinite() {
        return !(value instanceof Double d) || Double.isFinite(d);
    }

    /** The value as a double (may lose precision for huge integers). */
    public double doubleValue() {
        return value.doubleValue();
    }

    /** The value as a {@link BigInteger}; only valid for integers. */
    public BigInteger toBigInteger() {
        if (value instanceof BigInteger big) {
            return big;
        }
        if (value instanceof Long l) {
            return BigInteger.valueOf(l);
        }
        throw new IllegalStateException("not an integer: " + value);
    }
}
