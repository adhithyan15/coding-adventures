package com.codingadventures.jsonvalue;

import com.codingadventures.jsonparser.JsonParser;
import com.codingadventures.lexer.LexerError;
import com.codingadventures.lexer.Token;
import com.codingadventures.parser.ASTNode;
import com.codingadventures.parser.GrammarParseError;
import java.math.BigInteger;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.regex.Pattern;

/**
 * JsonValues - the conversions between JSON text, the parser's AST,
 * {@link JsonValue} trees and plain Java objects (D20, "json-value").
 *
 * <pre>
 *   text --parse--> AST --fromAst--> JsonValue --toNative--> Map / List / String / ...
 *                                        ^                        |
 *                                        +------ fromNative ------+
 * </pre>
 *
 * <h2>The native mapping</h2>
 *
 * <pre>
 *   JsonValue                 native Java value
 *   ------------------------  ---------------------------------------------
 *   JsonObject                {@code LinkedHashMap<String, Object>} (ordered)
 *   JsonArray                 {@code ArrayList<Object>}
 *   JsonString                {@code String}
 *   JsonNumber (integer)      {@code Long}, or {@code BigInteger} if it does not fit
 *   JsonNumber (decimal)      {@code Double}
 *   JsonBool                  {@code Boolean}
 *   JsonNull                  {@code null}
 * </pre>
 *
 * <p>{@link #fromNative} is more forgiving than {@link #toNative} is
 * precise: it also accepts any {@code Map} with {@code String} keys, any
 * {@code List}, object arrays, and the other Java number types.
 *
 * <h2>Limits</h2>
 *
 * Everything here is recursive, so nesting is capped at {@link #MAX_DEPTH}
 * levels; deeper input (or a native structure that contains itself) is
 * reported as a {@link JsonValueError} instead of overflowing the stack.
 */
public final class JsonValues {

    /**
     * Deepest nesting of arrays/objects accepted by parsing and the
     * conversions.
     *
     * <p>Why 128 and not, say, 1000? The generic grammar parser underneath
     * json-parser is recursive descent with several stack frames per nesting
     * level. On a JVM thread with the default 1 MB stack it overflows somewhere
     * between 128 and 200 levels, so 128 is the deepest limit it can honour
     * with headroom. Real configuration and fixture files rarely nest past a
     * dozen levels. Raising this needs an iterative parser, not a larger number.
     */
    public static final int MAX_DEPTH = 128;

    private JsonValues() {}

    // ------------------------------------------------------------------
    // text -> JsonValue
    // ------------------------------------------------------------------

    /**
     * Parses JSON text into a {@link JsonValue}: lexer, then parser, then
     * {@link #fromAst}.
     *
     * @throws JsonValueError if the text is not exactly one valid JSON value
     */
    public static JsonValue parse(String text) {
        if (text == null) {
            throw new JsonValueError("JSON text must not be null");
        }
        rejectExcessiveNesting(text);
        try {
            return fromAst(JsonParser.parse(text));
        } catch (LexerError e) {
            throw new JsonValueError(
                    "invalid JSON at line " + e.getLine() + ", column " + e.getColumn()
                            + ": " + e.getMessage(), e);
        } catch (GrammarParseError e) {
            Token t = e.getToken();
            String where = t == null ? "" : " at line " + t.getLine() + ", column " + t.getColumn();
            throw new JsonValueError("invalid JSON" + where + ": " + e.getMessage(), e);
        } catch (StackOverflowError e) {
            throw new JsonValueError("JSON nesting is too deep", e);
        }
    }

    /**
     * Rejects text whose brackets nest deeper than {@link #MAX_DEPTH} before
     * the recursive grammar parser ever sees it.
     *
     * <p>Why a pre-scan? The generic grammar parser recurses several stack
     * frames per nesting level, so input like {@code [[[[...]]]]} five thousand
     * levels deep would exhaust the thread stack long before {@link #fromAst}
     * could count depth. Catching {@link StackOverflowError} afterwards is only
     * a backstop: the JVM gives no guarantee that state is sane after one. This
     * linear scan is the real guard.
     *
     * <p>It tracks just enough lexical state to ignore brackets inside strings:
     *
     * <pre>
     *   character        outside a string          inside a string
     *   ---------        ----------------          ---------------
     *   "                enter string              leave string
     *   \               (not valid JSON anyway)   skip next character
     *   [ or {           depth + 1, check limit    ignored
     *   ] or }           depth - 1                 ignored
     * </pre>
     *
     * Malformed input (unbalanced brackets, a stray backslash) is left for the
     * lexer and parser to report with a proper position.
     */
    private static void rejectExcessiveNesting(String text) {
        int depth = 0;
        boolean inString = false;
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            if (inString) {
                if (c == '\\') {
                    i++; // the escaped character cannot end the string
                } else if (c == '"') {
                    inString = false;
                }
            } else if (c == '"') {
                inString = true;
            } else if (c == '[' || c == '{') {
                depth++;
                if (depth > MAX_DEPTH) {
                    throw new JsonValueError(
                            "JSON nesting is deeper than " + MAX_DEPTH + " levels");
                }
            } else if (c == ']' || c == '}') {
                depth--;
                if (depth < 0) {
                    // A closer with nothing open. Stop here rather than let a
                    // negative count buy extra nesting headroom later on.
                    throw new JsonValueError("unbalanced '" + c + "' in JSON text");
                }
            }
        }
    }

    /**
     * Parses JSON text straight to native Java values; equivalent to
     * {@code toNative(parse(text))}.
     */
    public static Object parseNative(String text) {
        return toNative(parse(text));
    }

    // ------------------------------------------------------------------
    // AST -> JsonValue
    // ------------------------------------------------------------------

    /**
     * Converts a json-parser AST into a {@link JsonValue}.
     *
     * <p>The walk dispatches on the rule name, exactly as D20 describes:
     *
     * <ul>
     *   <li>{@code value}: unwrap to the one meaningful child and recurse
     *       (the parser wraps the root value twice, which this handles for free);
     *   <li>{@code object}: collect each {@code pair} child into an ordered map;
     *   <li>{@code pair}: a STRING key token plus a value;
     *   <li>{@code array}: collect each {@code value} child (bare value tokens are
     *       tolerated too).
     * </ul>
     *
     * @throws JsonValueError if the tree has an unexpected shape or a token
     *     holds an invalid string or number
     */
    public static JsonValue fromAst(ASTNode node) {
        return fromAst(node, 0);
    }

    /**
     * Converts one value-bearing token (STRING, NUMBER, TRUE, FALSE, NULL) to a
     * {@link JsonValue}. Structural tokens such as LBRACE are rejected.
     */
    public static JsonValue fromToken(Token token) {
        if (token == null) {
            throw new JsonValueError("null token");
        }
        return switch (token.effectiveTypeName()) {
            case "STRING" -> new JsonString(decodeString(token.getValue()));
            case "NUMBER" -> parseNumber(token.getValue());
            case "TRUE" -> JsonBool.TRUE;
            case "FALSE" -> JsonBool.FALSE;
            case "NULL" -> JsonNull.INSTANCE;
            default -> throw new JsonValueError(
                    "token " + token.effectiveTypeName() + " does not hold a JSON value");
        };
    }

    private static JsonValue fromAst(ASTNode node, int depth) {
        if (node == null) {
            throw new JsonValueError("null AST node");
        }
        if (depth > MAX_DEPTH) {
            throw new JsonValueError("JSON nesting is deeper than " + MAX_DEPTH + " levels");
        }
        switch (node.getRuleName()) {
            case "value":
                for (Object child : node.getChildren()) {
                    if (child instanceof ASTNode n) {
                        return fromAst(n, depth);
                    }
                    if (child instanceof Token t && isValueToken(t)) {
                        return fromToken(t);
                    }
                }
                throw new JsonValueError("'value' node has no value child");
            case "object":
                return objectFromAst(node, depth);
            case "array":
                return arrayFromAst(node, depth);
            case "pair":
                throw new JsonValueError("a 'pair' is only meaningful inside an object");
            default:
                throw new JsonValueError("unexpected AST rule '" + node.getRuleName() + "'");
        }
    }

    private static boolean isValueToken(Token t) {
        return switch (t.effectiveTypeName()) {
            case "STRING", "NUMBER", "TRUE", "FALSE", "NULL" -> true;
            default -> false;
        };
    }

    private static JsonValue objectFromAst(ASTNode node, int depth) {
        Map<String, JsonValue> pairs = new LinkedHashMap<>();
        for (Object child : node.getChildren()) {
            if (child instanceof ASTNode pair && pair.getRuleName().equals("pair")) {
                String key = null;
                JsonValue value = null;
                for (Object part : pair.getChildren()) {
                    if (key == null && part instanceof Token t && t.effectiveTypeName().equals("STRING")) {
                        key = decodeString(t.getValue());
                    } else if (value == null && part instanceof ASTNode n) {
                        value = fromAst(n, depth + 1);
                    } else if (key != null && value == null && part instanceof Token t && isValueToken(t)) {
                        value = fromToken(t);
                    }
                }
                if (key == null || value == null) {
                    throw new JsonValueError("malformed 'pair' node");
                }
                pairs.put(key, value); // a repeated key keeps its slot; the last value wins
            }
        }
        return new JsonObject(pairs);
    }

    private static JsonValue arrayFromAst(ASTNode node, int depth) {
        List<JsonValue> elements = new ArrayList<>();
        for (Object child : node.getChildren()) {
            if (child instanceof ASTNode n && n.getRuleName().equals("value")) {
                elements.add(fromAst(n, depth + 1));
            } else if (child instanceof Token t && isValueToken(t)) {
                elements.add(fromToken(t)); // tolerated: element not wrapped in a 'value' node
            }
        }
        return new JsonArray(elements);
    }

    // ------------------------------------------------------------------
    // Token text -> values
    // ------------------------------------------------------------------

    /**
     * RFC 8259 number grammar: optional minus, an integer part with no leading
     * zero, an optional fraction, an optional exponent. The lexer's NUMBER
     * pattern is looser (it also matches {@code 01} or {@code 1e}), so the
     * real check happens here.
     */
    private static final Pattern NUMBER = Pattern.compile("-?(?:0|[1-9][0-9]*)(\\.[0-9]+)?([eE][+-]?[0-9]+)?");

    /**
     * Longest number literal accepted, in characters.
     *
     * <p>{@code new BigInteger(String)} takes time quadratic in the digit
     * count, so a few megabytes of digits in hostile input would cost seconds
     * of CPU. 4,300 matches CPython's default {@code int_max_str_digits}, the
     * same defence for the same reason, and is far beyond any real value.
     */
    public static final int MAX_NUMBER_LENGTH = 4300;

    private static JsonValue parseNumber(String text) {
        if (text.length() > MAX_NUMBER_LENGTH) {
            throw new JsonValueError(
                    "JSON number is longer than " + MAX_NUMBER_LENGTH + " characters");
        }
        if (!NUMBER.matcher(text).matches()) {
            throw new JsonValueError("invalid JSON number: " + text);
        }
        boolean decimal = text.indexOf('.') >= 0 || text.indexOf('e') >= 0 || text.indexOf('E') >= 0;
        if (!decimal) {
            return new JsonNumber(new BigInteger(text));
        }
        double d = Double.parseDouble(text);
        if (!Double.isFinite(d)) {
            throw new JsonValueError("JSON number out of range: " + text);
        }
        return new JsonNumber(d);
    }

    /**
     * Turns a STRING token's text into the string it denotes.
     *
     * <p>The Java grammar lexer hands over the token exactly as written: with
     * the surrounding quotes and with escape sequences still undecoded. This
     * strips the quotes and decodes {@code \" \\ \/ \b \f \n \r \t} and
     * {@code backslash-u-XXXX}. Two such escapes forming a surrogate pair
     * simply become two UTF-16 chars, i.e. one code point. Raw control
     * characters (U+0000 to U+001F) are illegal inside JSON strings.
     */
    static String decodeString(String raw) {
        int n = raw.length();
        if (n < 2 || raw.charAt(0) != '"' || raw.charAt(n - 1) != '"') {
            throw new JsonValueError("invalid JSON string: " + raw);
        }
        StringBuilder out = new StringBuilder(n - 2);
        int i = 1;
        int end = n - 1;
        while (i < end) {
            char c = raw.charAt(i++);
            if (c < 0x20) {
                throw new JsonValueError("unescaped control character in JSON string");
            }
            if (c != '\\') {
                out.append(c);
                continue;
            }
            if (i >= end) {
                throw new JsonValueError("dangling backslash in JSON string");
            }
            char e = raw.charAt(i++);
            switch (e) {
                case '"' -> out.append('"');
                case '\\' -> out.append('\\');
                case '/' -> out.append('/');
                case 'b' -> out.append('\b');
                case 'f' -> out.append('\f');
                case 'n' -> out.append('\n');
                case 'r' -> out.append('\r');
                case 't' -> out.append('\t');
                case 'u' -> {
                    if (i + 4 > end) {
                        throw new JsonValueError("truncated \\u escape in JSON string");
                    }
                    int code = 0;
                    for (int k = 0; k < 4; k++) {
                        int digit = Character.digit(raw.charAt(i + k), 16);
                        if (digit < 0) {
                            throw new JsonValueError("bad \\u escape in JSON string");
                        }
                        code = code * 16 + digit;
                    }
                    i += 4;
                    out.append((char) code);
                }
                default -> throw new JsonValueError("invalid escape \\" + e + " in JSON string");
            }
        }
        return out.toString();
    }

    // ------------------------------------------------------------------
    // JsonValue -> native
    // ------------------------------------------------------------------

    /**
     * Converts a {@link JsonValue} to plain Java objects (see the class
     * comment for the mapping). Objects become insertion-ordered
     * {@code LinkedHashMap}s; JSON null becomes Java {@code null}.
     */
    public static Object toNative(JsonValue value) {
        return toNative(value, 0);
    }

    private static Object toNative(JsonValue value, int depth) {
        if (value == null) {
            throw new JsonValueError("null JsonValue");
        }
        if (depth > MAX_DEPTH) {
            throw new JsonValueError("JSON nesting is deeper than " + MAX_DEPTH + " levels");
        }
        return switch (value) {
            case JsonObject o -> {
                Map<String, Object> map = new LinkedHashMap<>();
                for (Map.Entry<String, JsonValue> e : o.pairs().entrySet()) {
                    map.put(e.getKey(), toNative(e.getValue(), depth + 1));
                }
                yield map;
            }
            case JsonArray a -> {
                List<Object> list = new ArrayList<>(a.elements().size());
                for (JsonValue element : a.elements()) {
                    list.add(toNative(element, depth + 1));
                }
                yield list;
            }
            case JsonString s -> s.value();
            case JsonNumber n -> n.value();
            case JsonBool b -> b.value();
            case JsonNull ignored -> null;
        };
    }

    // ------------------------------------------------------------------
    // native -> JsonValue
    // ------------------------------------------------------------------

    /**
     * Converts plain Java objects to a {@link JsonValue}.
     *
     * <p>Accepted: {@code null}, {@code Boolean}, {@code String},
     * {@code Byte/Short/Integer/Long/BigInteger} (integers),
     * {@code Float/Double/BigDecimal} (decimals), {@code List}, {@code Object[]},
     * {@code Map} with {@code String} keys, and values that already are
     * {@link JsonValue}s (passed through).
     *
     * @throws JsonValueError for anything else (characters, dates, arbitrary
     *     objects, maps with non-String keys, self-referential structures)
     */
    public static JsonValue fromNative(Object value) {
        return fromNative(value, 0);
    }

    private static JsonValue fromNative(Object value, int depth) {
        if (depth > MAX_DEPTH) {
            throw new JsonValueError(
                    "native value is nested deeper than " + MAX_DEPTH + " levels (cyclic?)");
        }
        if (value == null) {
            return JsonNull.INSTANCE;
        }
        if (value instanceof JsonValue already) {
            return already;
        }
        if (value instanceof String s) {
            return new JsonString(s);
        }
        if (value instanceof Boolean b) {
            return b ? JsonBool.TRUE : JsonBool.FALSE;
        }
        if (value instanceof Byte || value instanceof Short || value instanceof Integer
                || value instanceof Long || value instanceof BigInteger
                || value instanceof Float || value instanceof Double
                || value instanceof java.math.BigDecimal) {
            return new JsonNumber((Number) value);
        }
        if (value instanceof Map<?, ?> map) {
            Map<String, JsonValue> pairs = new LinkedHashMap<>();
            for (Map.Entry<?, ?> e : map.entrySet()) {
                if (!(e.getKey() instanceof String key)) {
                    throw new JsonValueError("JSON object keys must be strings, got "
                            + (e.getKey() == null ? "null" : e.getKey().getClass().getName()));
                }
                pairs.put(key, fromNative(e.getValue(), depth + 1));
            }
            return new JsonObject(pairs);
        }
        if (value instanceof List<?> list) {
            List<JsonValue> elements = new ArrayList<>(list.size());
            for (Object element : list) {
                elements.add(fromNative(element, depth + 1));
            }
            return new JsonArray(elements);
        }
        if (value instanceof Object[] array) {
            List<JsonValue> elements = new ArrayList<>(array.length);
            for (Object element : array) {
                elements.add(fromNative(element, depth + 1));
            }
            return new JsonArray(elements);
        }
        throw new JsonValueError("cannot convert " + value.getClass().getName() + " to JSON");
    }
}
