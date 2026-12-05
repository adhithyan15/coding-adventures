package com.codingadventures.testbootstrap.tfv;

import java.math.BigInteger;
import java.util.HashSet;
import java.util.List;
import java.util.Objects;
import java.util.Optional;
import java.util.Set;

/**
 * Typed AST of a TFV v1 value (TF01 section 2.2).
 *
 * <p>Every value in a TFV stream belongs to one of eight closed variants:
 *
 * <pre>
 *   N                 Null
 *   T / F             Bool
 *   I&lt;int&gt;            Int     (arbitrary-precision BigInteger, at most 1,000 digits)
 *   D&lt;16 hex&gt;         F64     (exact IEEE-754 64-bit pattern, preserving -0 and NaN payloads)
 *   X&lt;hex&gt;            Bytes
 *   S&lt;hex&gt;            Text    (strict UTF-8)
 *   L&lt;n&gt; v1..vn       ListVal
 *   M&lt;n&gt; k1 v1..kn vn MapVal  (distinct keys under TF01 deep equality)
 * </pre>
 *
 * <p>Notice there is no general {@code equals} override to substitute for
 * {@link Tfv#valuesEqual(TfvValue, TfvValue)}: TF01 deep equality treats every
 * NaN payload as equal and keeps {@code -0.0} distinct from {@code +0.0},
 * whereas Java's default record equality on {@code F64(long bits)} would compare
 * raw bits without NaN canonicalisation.
 */
public sealed interface TfvValue
    permits TfvValue.Null,
        TfvValue.Bool,
        TfvValue.Int,
        TfvValue.F64,
        TfvValue.Bytes,
        TfvValue.Text,
        TfvValue.ListVal,
        TfvValue.MapVal {

  /** Singleton null value ({@code N}). */
  Null NULL = new Null();

  /** Singleton boolean true ({@code T}). */
  Bool TRUE = new Bool(true);

  /** Singleton boolean false ({@code F}). */
  Bool FALSE = new Bool(false);

  /** TFV null ({@code N}). */
  record Null() implements TfvValue {}

  /** TFV boolean ({@code T} or {@code F}). */
  record Bool(boolean value) implements TfvValue {}

  /**
   * TFV integer ({@code I<int>}), backed by {@link BigInteger} and bounded to at
   * most {@link Tfv#MAX_INT_DIGITS} decimal digits (sign excluded).
   */
  record Int(BigInteger value) implements TfvValue {
    public Int {
      Objects.requireNonNull(value, "integer value must not be null");
      int digits = value.abs().toString().length();
      if (digits > Tfv.MAX_INT_DIGITS) {
        throw new IllegalArgumentException(
            "integer of " + digits + " digits exceeds " + Tfv.MAX_INT_DIGITS);
      }
    }
  }

  /**
   * TFV 64-bit IEEE-754 float ({@code D<16 hex>}), storing the exact raw bit
   * pattern so {@code -0.0} and signaling/quiet NaN payloads survive round-trips.
   */
  record F64(long bits) implements TfvValue {}

  /** TFV byte sequence ({@code X<hex>}), defensively copied. */
  record Bytes(byte[] value) implements TfvValue {
    public Bytes {
      Objects.requireNonNull(value, "bytes value must not be null");
      value = value.clone();
    }

    @Override
    public byte[] value() {
      return value.clone();
    }
  }

  /** TFV UTF-8 text ({@code S<hex>}). */
  record Text(String value) implements TfvValue {
    public Text {
      Objects.requireNonNull(value, "text value must not be null");
    }
  }

  /** TFV ordered list ({@code L<n> ...}). */
  record ListVal(List<TfvValue> items) implements TfvValue {
    public ListVal {
      items = List.copyOf(Objects.requireNonNull(items, "list items must not be null"));
    }
  }

  /** TFV ordered map ({@code M<n> ...}) whose keys are pairwise non-deep-equal. */
  record MapVal(List<Entry> entries) implements TfvValue {
    /** One key/value entry inside a {@link MapVal}. */
    public record Entry(TfvValue key, TfvValue value) {
      public Entry {
        Objects.requireNonNull(key, "map key must not be null");
        Objects.requireNonNull(value, "map value must not be null");
      }
    }

    public MapVal {
      entries = List.copyOf(Objects.requireNonNull(entries, "map entries must not be null"));
    }
  }

  static Null ofNull() {
    return NULL;
  }

  static Bool of(boolean value) {
    return value ? TRUE : FALSE;
  }

  static Int of(long value) {
    return new Int(BigInteger.valueOf(value));
  }

  static Int of(BigInteger value) {
    return new Int(value);
  }

  /**
   * Captures the exact IEEE-754 bits of {@code value} via
   * {@link Double#doubleToRawLongBits(double)} so {@code -0.0} and distinct NaN
   * payloads are preserved.
   */
  static F64 f64(double value) {
    return new F64(Double.doubleToRawLongBits(value));
  }

  static F64 f64Bits(long rawBits) {
    return new F64(rawBits);
  }

  static Bytes bytes(byte[] value) {
    return new Bytes(value);
  }

  static Text text(String value) {
    return new Text(value);
  }

  static ListVal list(List<TfvValue> items) {
    return new ListVal(items);
  }

  static ListVal list(TfvValue... items) {
    return new ListVal(List.of(items));
  }

  /**
   * Constructs a {@link MapVal}, rejecting duplicate keys under TF01 deep
   * equality (for example two different NaN payloads).
   */
  static MapVal map(List<MapVal.Entry> entries) {
    Objects.requireNonNull(entries, "map entries must not be null");
    Set<String> seenKeys = new HashSet<>(entries.size() * 2);
    for (MapVal.Entry entry : entries) {
      Objects.requireNonNull(entry, "map entry must not be null");
      if (!seenKeys.add(Tfv.canonicalKey(entry.key()))) {
        throw new IllegalArgumentException("map has two deep-equal keys");
      }
    }
    return new MapVal(entries);
  }

  default boolean isNull() {
    return this instanceof Null;
  }

  default Optional<Boolean> asBool() {
    return this instanceof Bool b ? Optional.of(b.value()) : Optional.empty();
  }

  default Optional<BigInteger> asBigInteger() {
    return this instanceof Int i ? Optional.of(i.value()) : Optional.empty();
  }

  /**
   * Returns this integer's unsigned 64-bit bits as a {@code long} if it lies in
   * {@code [0, 2^64 - 1]}.
   */
  default Optional<Long> asU64() {
    if (this instanceof Int i && i.value().signum() >= 0 && i.value().bitLength() <= 64) {
      return Optional.of(i.value().longValue());
    }
    return Optional.empty();
  }

  default Optional<Long> asF64Bits() {
    return this instanceof F64 f ? Optional.of(f.bits()) : Optional.empty();
  }

  default Optional<byte[]> asBytes() {
    return this instanceof Bytes b ? Optional.of(b.value()) : Optional.empty();
  }

  default Optional<String> asText() {
    return this instanceof Text t ? Optional.of(t.value()) : Optional.empty();
  }

  default Optional<List<TfvValue>> asList() {
    return this instanceof ListVal l ? Optional.of(l.items()) : Optional.empty();
  }

  default Optional<List<MapVal.Entry>> asMap() {
    return this instanceof MapVal m ? Optional.of(m.entries()) : Optional.empty();
  }
}
