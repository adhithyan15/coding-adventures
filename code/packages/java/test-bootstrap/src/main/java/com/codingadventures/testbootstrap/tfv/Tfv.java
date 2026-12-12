package com.codingadventures.testbootstrap.tfv;

import java.io.Serial;
import java.math.BigInteger;
import java.nio.ByteBuffer;
import java.nio.CharBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Objects;
import java.util.Set;

/**
 * Strict parser, validator, canonical encoder, and deep-equality engine for
 * TFV v1, the line format that carries test corpora between languages (TF01
 * section 2 and section 3.1).
 *
 * <h2>The format in one screen</h2>
 *
 * <pre>
 *   tfv 1
 *   # comment
 *   &lt;id&gt; R&lt;n&gt; K&lt;field&gt; &lt;value&gt; K&lt;field&gt; &lt;value&gt; ...
 * </pre>
 *
 * A value is one of
 *
 * <pre>
 *   N  T  F                 null, true, false
 *   I&lt;int&gt;                  canonical decimal integer, at most 1000 digits
 *   D&lt;16 hex&gt;               IEEE-754 bit pattern, lowercase
 *   X&lt;hex&gt;  S&lt;hex&gt;          bytes / UTF-8 text as even-length lowercase hex
 *   L&lt;n&gt; v1 ... vn          list
 *   M&lt;n&gt; k1 v1 ... kn vn    map; no two keys deep-equal
 * </pre>
 *
 * Tokens are separated by exactly one ASCII space. Anything else is rejected:
 * uppercase or odd-length hex, {@code I-0}, {@code I007}, a count that disagrees
 * with the tokens, trailing tokens, doubled spaces, a duplicate field or record
 * id, invalid UTF-8 inside S, a carriage return in a record line, nesting deeper
 * than 64 containers, and integers of more than 1000 digits.
 *
 * <p>Worked example. {@code "tfv 1\nr R1 Kop S706274 Kdata XFF\n"} fails: XFF is
 * uppercase hex (and odd length). {@code "bad header\n"} fails: the first line
 * must be exactly {@code tfv 1}.
 */
public final class Tfv {
  /** The exact first line of every TFV file. */
  public static final String HEADER = "tfv 1";

  /** Deepest container nesting accepted (outermost is 1). */
  public static final int MAX_DEPTH = 64;

  /** Digits of an integer token (sign excluded). */
  public static final int MAX_INT_DIGITS = 1000;

  /** Maximum input size enforced by {@link #validate(String)} (1 MiB). */
  public static final int MAX_INPUT = 1 << 20;

  /** Canonical quiet NaN bit pattern used when comparing IEEE-754 floats. */
  public static final long CANONICAL_NAN_BITS = 0x7ff8_0000_0000_0000L;

  private static final char[] HEX_DIGITS = "0123456789abcdef".toCharArray();

  private Tfv() {}

  /** Rejection thrown on any violation of TFV v1 syntax or bounds. */
  public static final class InvalidTfvException extends RuntimeException {
    @Serial private static final long serialVersionUID = 1L;

    private final int line;

    public InvalidTfvException(String message) {
      super("invalid TFV: " + message);
      this.line = 0;
    }

    public InvalidTfvException(int line, String message) {
      super("invalid TFV: line " + line + ": " + message);
      this.line = line;
    }

    /** 1-based line number of the error, or 0 when not tied to a single line. */
    public int line() {
      return line;
    }
  }

  private static String q(String s) {
    final int limit = 64;
    String shown = s.length() > limit ? s.substring(0, limit) + "..." : s;
    return "\"" + shown.replace("\\", "\\\\").replace("\"", "\\\"") + "\"";
  }

  /** True when {@code text} is a well-formed TFV v1 document. Never throws. */
  public static boolean isValid(String text) {
    try {
      validate(text);
      return true;
    } catch (InvalidTfvException e) {
      return false;
    }
  }

  /**
   * Returns normally when {@code text} is a well-formed TFV v1 document within
   * {@link #MAX_INPUT} chars and throws {@link InvalidTfvException} otherwise.
   * Reserves no memory from a count in the input.
   */
  public static void validate(String text) {
    if (text == null) {
      throw new InvalidTfvException("input must not be null");
    }
    if (text.length() > MAX_INPUT) {
      throw new InvalidTfvException("input of " + text.length() + " chars exceeds " + MAX_INPUT);
    }
    parseFile(text);
  }

  /**
   * Parses a complete TFV v1 document into typed {@link TfvRecord}s, enforcing
   * every syntactic, UTF-8, depth, digit, and uniqueness rule in TF01 section 2.
   */
  public static List<TfvRecord> parseFile(String text) {
    if (text == null) {
      throw new InvalidTfvException("input must not be null");
    }
    try {
      StandardCharsets.UTF_8
          .newEncoder()
          .onMalformedInput(CodingErrorAction.REPORT)
          .onUnmappableCharacter(CodingErrorAction.REPORT)
          .encode(CharBuffer.wrap(text));
    } catch (CharacterCodingException e) {
      throw new InvalidTfvException("document is not valid UTF-8");
    }
    String[] lines = text.split("\n", -1);
    int count = lines.length;
    if (lines[count - 1].isEmpty()) {
      count--; // the final newline is optional
    }
    if (count == 0 || !lines[0].equals(HEADER)) {
      throw new InvalidTfvException(1, "the first line must be exactly " + q(HEADER));
    }
    List<TfvRecord> records = new ArrayList<>();
    Set<String> seenIds = new HashSet<>();
    for (int n = 1; n < count; n++) {
      String line = lines[n];
      if (line.isEmpty() || line.charAt(0) == '#') {
        continue; // blank and comment lines are skipped whole
      }
      int lineNumber = n + 1;
      TfvRecord record = parseRecord(line, lineNumber);
      if (!seenIds.add(record.id())) {
        throw new InvalidTfvException(lineNumber, "duplicate record id " + q(record.id()));
      }
      records.add(record);
    }
    return List.copyOf(records);
  }

  private static boolean isIdChar(char c) {
    return (c >= 'a' && c <= 'z')
        || (c >= 'A' && c <= 'Z')
        || (c >= '0' && c <= '9')
        || c == '.'
        || c == '_'
        || c == '/'
        || c == '-';
  }

  private static boolean validId(String s) {
    if (s.isEmpty()) {
      return false;
    }
    for (int i = 0; i < s.length(); i++) {
      if (!isIdChar(s.charAt(i))) {
        return false;
      }
    }
    return true;
  }

  private static boolean validFieldName(String s) {
    if (s.isEmpty() || s.charAt(0) < 'a' || s.charAt(0) > 'z') {
      return false;
    }
    for (int i = 1; i < s.length(); i++) {
      char c = s.charAt(i);
      if (!((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_')) {
        return false;
      }
    }
    return true;
  }

  private static final class Reader {
    private final String[] tokens;
    private final int lineNumber;
    private int pos;

    Reader(String[] tokens, int start, int lineNumber) {
      this.tokens = tokens;
      this.pos = start;
      this.lineNumber = lineNumber;
    }

    String next() {
      if (pos >= tokens.length) {
        throw new InvalidTfvException(lineNumber, "record ends early");
      }
      return tokens[pos++];
    }

    TfvValue value(int depth) {
      String tok = next();
      char tag = tok.charAt(0);
      String body = tok.substring(1);
      switch (tag) {
        case 'N':
          if (!body.isEmpty()) {
            throw new InvalidTfvException(lineNumber, "unexpected body in " + q(tok));
          }
          return TfvValue.NULL;
        case 'T':
          if (!body.isEmpty()) {
            throw new InvalidTfvException(lineNumber, "unexpected body in " + q(tok));
          }
          return TfvValue.TRUE;
        case 'F':
          if (!body.isEmpty()) {
            throw new InvalidTfvException(lineNumber, "unexpected body in " + q(tok));
          }
          return TfvValue.FALSE;
        case 'I':
          return new TfvValue.Int(parseCanonicalInt(body, lineNumber));
        case 'D':
          {
            byte[] raw = lowerHexBytes(body);
            if (body.length() != 16 || raw == null) {
              throw new InvalidTfvException(
                  lineNumber, "float needs exactly 16 lowercase hex digits: " + q(tok));
            }
            long bits = Long.parseUnsignedLong(body, 16);
            return new TfvValue.F64(bits);
          }
        case 'X':
          {
            byte[] raw = lowerHexBytes(body);
            if (raw == null) {
              throw new InvalidTfvException(
                  lineNumber, "bytes need even-length lowercase hex: " + q(tok));
            }
            return new TfvValue.Bytes(raw);
          }
        case 'S':
          {
            byte[] raw = lowerHexBytes(body);
            if (raw == null) {
              throw new InvalidTfvException(
                  lineNumber, "text needs even-length lowercase hex: " + q(tok));
            }
            try {
              String decoded =
                  StandardCharsets.UTF_8
                      .newDecoder()
                      .onMalformedInput(CodingErrorAction.REPORT)
                      .onUnmappableCharacter(CodingErrorAction.REPORT)
                      .decode(ByteBuffer.wrap(raw))
                      .toString();
              return new TfvValue.Text(decoded);
            } catch (CharacterCodingException e) {
              throw new InvalidTfvException(lineNumber, "text is not strict UTF-8: " + q(tok));
            }
          }
        case 'L', 'M':
          return container(tag, body, depth);
        default:
          throw new InvalidTfvException(lineNumber, "unknown tag in " + q(tok));
      }
    }

    private TfvValue container(char tag, String body, int depth) {
      if (depth + 1 > MAX_DEPTH) {
        throw new InvalidTfvException(lineNumber, "nesting deeper than " + MAX_DEPTH);
      }
      int count = canonicalNat(body, lineNumber);
      if (tag == 'L') {
        List<TfvValue> items = new ArrayList<>();
        for (int i = 0; i < count; i++) {
          items.add(value(depth + 1));
        }
        return new TfvValue.ListVal(items);
      }
      Set<String> seenKeys = new HashSet<>();
      List<TfvValue.MapVal.Entry> entries = new ArrayList<>();
      for (int i = 0; i < count; i++) {
        TfvValue k = value(depth + 1);
        TfvValue v = value(depth + 1);
        if (!seenKeys.add(canonicalKey(k))) {
          throw new InvalidTfvException(lineNumber, "duplicate map key");
        }
        entries.add(new TfvValue.MapVal.Entry(k, v));
      }
      return new TfvValue.MapVal(entries);
    }
  }

  private static TfvRecord parseRecord(String line, int lineNumber) {
    if (line.indexOf('\r') >= 0) {
      throw new InvalidTfvException(lineNumber, "carriage return in a record line");
    }
    String[] tokens = line.split(" ", -1);
    for (String t : tokens) {
      if (t.isEmpty()) {
        throw new InvalidTfvException(lineNumber, "leading, trailing or doubled space");
      }
    }
    if (tokens.length < 2) {
      throw new InvalidTfvException(lineNumber, "a record needs an id and R<n>");
    }
    String id = tokens[0];
    if (!validId(id)) {
      throw new InvalidTfvException(lineNumber, "bad record id " + q(id));
    }
    if (tokens[1].charAt(0) != 'R') {
      throw new InvalidTfvException(lineNumber, "expected R<n>, got " + q(tokens[1]));
    }
    int count = canonicalNat(tokens[1].substring(1), lineNumber);
    Reader r = new Reader(tokens, 2, lineNumber);
    Set<String> seenFields = new HashSet<>();
    List<TfvRecord.Field> fields = new ArrayList<>();
    for (int i = 0; i < count; i++) {
      String keyTok = r.next();
      String fieldName = keyTok.substring(1);
      if (keyTok.charAt(0) != 'K' || !validFieldName(fieldName)) {
        throw new InvalidTfvException(lineNumber, "bad field key " + q(keyTok));
      }
      if (!seenFields.add(fieldName)) {
        throw new InvalidTfvException(lineNumber, "duplicate field " + q(fieldName));
      }
      fields.add(new TfvRecord.Field(fieldName, r.value(0)));
    }
    if (r.pos != tokens.length) {
      throw new InvalidTfvException(lineNumber, "trailing tokens after the last field");
    }
    return new TfvRecord(id, fields);
  }

  // 0 or digits without a leading zero. A count too large for the tokens present
  // is rejected later as "record ends early", and no allocation depends on it.
  private static int canonicalNat(String s, int lineNumber) {
    if (s.isEmpty()) {
      throw new InvalidTfvException(lineNumber, "empty count");
    }
    for (int i = 0; i < s.length(); i++) {
      if (s.charAt(i) < '0' || s.charAt(i) > '9') {
        throw new InvalidTfvException(lineNumber, "non-digit in count " + q(s));
      }
    }
    if (s.length() > 1 && s.charAt(0) == '0') {
      throw new InvalidTfvException(lineNumber, "leading zero in count " + q(s));
    }
    if (s.length() > 9) {
      throw new InvalidTfvException(lineNumber, "count " + q(s) + " too large");
    }
    return Integer.parseInt(s);
  }

  private static byte[] lowerHexBytes(String s) {
    if (s.length() % 2 != 0) {
      return null;
    }
    byte[] out = new byte[s.length() / 2];
    for (int i = 0; i < s.length(); i += 2) {
      int hi = hexVal(s.charAt(i));
      int lo = hexVal(s.charAt(i + 1));
      if (hi < 0 || lo < 0) {
        return null;
      }
      out[i / 2] = (byte) (hi << 4 | lo);
    }
    return out;
  }

  private static int hexVal(char c) {
    if (c >= '0' && c <= '9') {
      return c - '0';
    }
    if (c >= 'a' && c <= 'f') {
      return c - 'a' + 10;
    }
    return -1;
  }

  private static BigInteger parseCanonicalInt(String body, int lineNumber) {
    boolean neg = body.startsWith("-");
    String digits = neg ? body.substring(1) : body;
    if (digits.isEmpty()) {
      throw new InvalidTfvException(lineNumber, "empty integer");
    }
    for (int i = 0; i < digits.length(); i++) {
      if (digits.charAt(i) < '0' || digits.charAt(i) > '9') {
        throw new InvalidTfvException(lineNumber, "non-digit in integer " + q(body));
      }
    }
    if (digits.charAt(0) == '0' && (digits.length() > 1 || neg)) {
      throw new InvalidTfvException(lineNumber, "non-canonical integer " + q(body));
    }
    if (digits.length() > MAX_INT_DIGITS) {
      throw new InvalidTfvException(
          lineNumber, "integer of " + digits.length() + " digits exceeds " + MAX_INT_DIGITS);
    }
    return new BigInteger(body);
  }

  // -------------------------------------------------------------------------
  // Canonical encoder (TF01 section 2.2, 8.1)
  // -------------------------------------------------------------------------

  /** Renders {@code value} in canonical TFV token notation (e.g. {@code L2 I1 S61}). */
  public static String encode(TfvValue value) {
    Objects.requireNonNull(value, "value must not be null");
    StringBuilder out = new StringBuilder();
    encodeInto(value, out);
    return out.toString();
  }

  /** Renders one {@link TfvRecord} line without a trailing newline. */
  public static String encodeRecord(TfvRecord record) {
    Objects.requireNonNull(record, "record must not be null");
    if (!validId(record.id())) {
      throw new InvalidTfvException("bad record id " + q(record.id()));
    }
    Set<String> seenFields = new HashSet<>();
    StringBuilder out = new StringBuilder();
    out.append(record.id()).append(" R").append(record.fields().size());
    for (TfvRecord.Field f : record.fields()) {
      if (!validFieldName(f.name())) {
        throw new InvalidTfvException("bad field name " + q(f.name()));
      }
      if (!seenFields.add(f.name())) {
        throw new InvalidTfvException("duplicate field " + q(f.name()));
      }
      out.append(" K").append(f.name()).append(' ');
      encodeInto(f.value(), out);
    }
    return out.toString();
  }

  /** Renders a complete TFV v1 document ending with {@code \n}. */
  public static String encodeFile(List<TfvRecord> records) {
    Objects.requireNonNull(records, "records must not be null");
    Set<String> seenIds = new HashSet<>();
    StringBuilder out = new StringBuilder(HEADER).append('\n');
    for (TfvRecord record : records) {
      if (!seenIds.add(record.id())) {
        throw new InvalidTfvException("duplicate record id " + q(record.id()));
      }
      out.append(encodeRecord(record)).append('\n');
    }
    return out.toString();
  }

  private static void encodeInto(TfvValue value, StringBuilder out) {
    switch (value) {
      case TfvValue.Null n -> out.append('N');
      case TfvValue.Bool b -> out.append(b.value() ? 'T' : 'F');
      case TfvValue.Int i -> out.append('I').append(i.value().toString());
      case TfvValue.F64 f -> out.append('D').append(hexU64(f.bits()));
      case TfvValue.Bytes b -> {
        out.append('X');
        appendHex(b.value(), out);
      }
      case TfvValue.Text t -> {
        out.append('S');
        appendHex(t.value().getBytes(StandardCharsets.UTF_8), out);
      }
      case TfvValue.ListVal l -> {
        out.append('L').append(l.items().size());
        for (TfvValue item : l.items()) {
          out.append(' ');
          encodeInto(item, out);
        }
      }
      case TfvValue.MapVal m -> {
        out.append('M').append(m.entries().size());
        for (TfvValue.MapVal.Entry entry : m.entries()) {
          out.append(' ');
          encodeInto(entry.key(), out);
          out.append(' ');
          encodeInto(entry.value(), out);
        }
      }
    }
  }

  private static String hexU64(long bits) {
    char[] chars = new char[16];
    for (int i = 15; i >= 0; i--) {
      chars[i] = HEX_DIGITS[(int) (bits & 0x0fL)];
      bits >>>= 4;
    }
    return new String(chars);
  }

  private static void appendHex(byte[] bytes, StringBuilder out) {
    for (byte b : bytes) {
      out.append(HEX_DIGITS[(b >>> 4) & 0x0f]).append(HEX_DIGITS[b & 0x0f]);
    }
  }

  // -------------------------------------------------------------------------
  // Deep equality & canonical IEEE-754 bit comparison (TF01 section 3.1)
  // -------------------------------------------------------------------------

  /**
   * Canonicalises IEEE-754 float64 bits: every NaN bit pattern (all exponent
   * bits 1 and non-zero mantissa) maps to {@link #CANONICAL_NAN_BITS}; every
   * other bit pattern (including {@code -0.0 = 0x8000000000000000} and
   * {@code +0.0 = 0x0000000000000000}) is returned unchanged.
   */
  public static long canonicalF64Bits(long rawBits) {
    long exponent = (rawBits >>> 52) & 0x7ffL;
    long mantissa = rawBits & 0x000f_ffff_ffff_ffffL;
    return (exponent == 0x7ffL && mantissa != 0L) ? CANONICAL_NAN_BITS : rawBits;
  }

  /**
   * Canonical IEEE-754 float64 equality over Java {@code double}s using
   * {@link Double#doubleToRawLongBits(double)}. Every NaN equals every NaN,
   * while {@code -0.0} does not equal {@code +0.0}.
   */
  public static boolean f64Equals(double a, double b) {
    return canonicalF64Bits(Double.doubleToRawLongBits(a))
        == canonicalF64Bits(Double.doubleToRawLongBits(b));
  }

  /**
   * Deep equality under TF01 section 3.1:
   *
   * <pre>
   *   null, bool    same value
   *   int           same mathematical BigInteger
   *   f64           same bits after canonicalising NaN (-0 != +0)
   *   bytes, text   same sequence; bytes never equal text
   *   list          same length and pairwise deep-equal
   *   map           same size; each key matched by a unique deep-equal key with deep-equal value
   *   different     never (I1 != D3ff0000000000000)
   * </pre>
   */
  public static boolean valuesEqual(TfvValue a, TfvValue b) {
    Objects.requireNonNull(a, "left value must not be null");
    Objects.requireNonNull(b, "right value must not be null");
    if (a instanceof TfvValue.Null && b instanceof TfvValue.Null) {
      return true;
    }
    if (a instanceof TfvValue.Bool x && b instanceof TfvValue.Bool y) {
      return x.value() == y.value();
    }
    if (a instanceof TfvValue.Int x && b instanceof TfvValue.Int y) {
      return x.value().equals(y.value());
    }
    if (a instanceof TfvValue.F64 x && b instanceof TfvValue.F64 y) {
      return canonicalF64Bits(x.bits()) == canonicalF64Bits(y.bits());
    }
    if (a instanceof TfvValue.Bytes x && b instanceof TfvValue.Bytes y) {
      return Arrays.equals(x.value(), y.value());
    }
    if (a instanceof TfvValue.Text x && b instanceof TfvValue.Text y) {
      return x.value().equals(y.value());
    }
    if (a instanceof TfvValue.ListVal xs && b instanceof TfvValue.ListVal ys) {
      List<TfvValue> aItems = xs.items();
      List<TfvValue> bItems = ys.items();
      if (aItems.size() != bItems.size()) {
        return false;
      }
      for (int i = 0; i < aItems.size(); i++) {
        if (!valuesEqual(aItems.get(i), bItems.get(i))) {
          return false;
        }
      }
      return true;
    }
    if (a instanceof TfvValue.MapVal xs && b instanceof TfvValue.MapVal ys) {
      List<TfvValue.MapVal.Entry> aEntries = xs.entries();
      List<TfvValue.MapVal.Entry> bEntries = ys.entries();
      if (aEntries.size() != bEntries.size()) {
        return false;
      }
      for (TfvValue.MapVal.Entry entry : aEntries) {
        TfvValue.MapVal.Entry match = null;
        int matches = 0;
        for (TfvValue.MapVal.Entry other : bEntries) {
          if (valuesEqual(entry.key(), other.key())) {
            match = other;
            matches++;
          }
        }
        if (matches != 1 || !valuesEqual(entry.value(), match.value())) {
          return false;
        }
      }
      return true;
    }
    return false;
  }

  /**
   * Produces an injective canonical key over equivalence classes of
   * {@link #valuesEqual(TfvValue, TfvValue)} so map-key duplicate detection
   * runs in O(n log n) rather than quadratic time.
   */
  static String canonicalKey(TfvValue v) {
    return switch (v) {
      case TfvValue.Null n -> "N";
      case TfvValue.Bool b -> b.value() ? "T" : "F";
      case TfvValue.Int i -> "I" + i.value().toString();
      case TfvValue.F64 f -> {
        long canon = canonicalF64Bits(f.bits());
        yield canon == CANONICAL_NAN_BITS ? "Dnan" : "D" + hexU64(canon);
      }
      case TfvValue.Bytes b -> {
        StringBuilder sb = new StringBuilder("X");
        appendHex(b.value(), sb);
        yield sb.toString();
      }
      case TfvValue.Text t -> {
        StringBuilder sb = new StringBuilder("S");
        appendHex(t.value().getBytes(StandardCharsets.UTF_8), sb);
        yield sb.toString();
      }
      case TfvValue.ListVal l -> {
        StringBuilder sb = new StringBuilder("L[");
        for (TfvValue item : l.items()) {
          sb.append(canonicalKey(item)).append(',');
        }
        yield sb.append(']').toString();
      }
      case TfvValue.MapVal m -> {
        List<String> entries = new ArrayList<>(m.entries().size());
        for (TfvValue.MapVal.Entry e : m.entries()) {
          entries.add("(" + canonicalKey(e.key()) + "=>" + canonicalKey(e.value()) + ")");
        }
        Collections.sort(entries);
        yield "M{" + String.join("", entries) + "}";
      }
    };
  }

  /**
   * Converts a Java object ({@code null}, {@link Boolean}, integer types,
   * {@link Float}/{@link Double} via {@link Double#doubleToRawLongBits(double)},
   * {@code byte[]}, {@link String}, {@link List}, {@link Map}, or
   * {@link TfvValue}) into a {@link TfvValue}.
   */
  public static TfvValue fromJava(Object obj) {
    return fromJava(obj, 0);
  }

  private static TfvValue fromJava(Object obj, int depth) {
    if (obj == null) {
      return TfvValue.NULL;
    }
    if (obj instanceof TfvValue tv) {
      return tv;
    }
    if (obj instanceof Boolean b) {
      return TfvValue.of(b);
    }
    if (obj instanceof Byte || obj instanceof Short || obj instanceof Integer || obj instanceof Long) {
      return TfvValue.of(((Number) obj).longValue());
    }
    if (obj instanceof BigInteger bi) {
      return TfvValue.of(bi);
    }
    if (obj instanceof Float f) {
      return TfvValue.f64(f.doubleValue());
    }
    if (obj instanceof Double d) {
      return TfvValue.f64(d);
    }
    if (obj instanceof byte[] raw) {
      return TfvValue.bytes(raw);
    }
    if (obj instanceof String s) {
      return TfvValue.text(s);
    }
    if (obj instanceof List<?> list) {
      if (depth >= MAX_DEPTH) {
        throw new IllegalArgumentException("nesting deeper than " + MAX_DEPTH);
      }
      List<TfvValue> items = new ArrayList<>(list.size());
      for (Object item : list) {
        items.add(fromJava(item, depth + 1));
      }
      return new TfvValue.ListVal(items);
    }
    if (obj instanceof Map<?, ?> map) {
      if (depth >= MAX_DEPTH) {
        throw new IllegalArgumentException("nesting deeper than " + MAX_DEPTH);
      }
      List<TfvValue.MapVal.Entry> entries = new ArrayList<>(map.size());
      for (Map.Entry<?, ?> e : map.entrySet()) {
        entries.add(
            new TfvValue.MapVal.Entry(
                fromJava(e.getKey(), depth + 1), fromJava(e.getValue(), depth + 1)));
      }
      return TfvValue.map(entries);
    }
    throw new IllegalArgumentException("unsupported value type: " + obj.getClass().getName());
  }
}
