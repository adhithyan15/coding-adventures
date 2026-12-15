package com.codingadventures.jsonserializer;

import static com.codingadventures.testbootstrap.l0.Expect.expect;

import com.codingadventures.jsonvalue.JsonArray;
import com.codingadventures.jsonvalue.JsonBool;
import com.codingadventures.jsonvalue.JsonNull;
import com.codingadventures.jsonvalue.JsonNumber;
import com.codingadventures.jsonvalue.JsonObject;
import com.codingadventures.jsonvalue.JsonString;
import com.codingadventures.jsonvalue.JsonValue;
import com.codingadventures.jsonvalue.JsonValueError;
import com.codingadventures.jsonvalue.JsonValues;
import com.codingadventures.testbootstrap.l0.BootstrapAssertionError;
import com.codingadventures.testbootstrap.l0.FailureIds;
import com.codingadventures.testbootstrap.l0.L0Runner;
import com.codingadventures.testbootstrap.l0.Suite;
import com.codingadventures.testbootstrap.l0.Verdict;
import java.math.BigInteger;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Tests for json-serializer, following D20 test cases 45 to 83 plus extras for
 * escapes, unicode, number formatting, configuration validation and deep
 * nesting. Run through the zero-dependency test-bootstrap harness.
 */
public final class JsonSerializerTest {

    private JsonSerializerTest() {}

    public static void main(String[] args) {
        Suite suite = new Suite();
        // compact (45-63)
        add(suite, "compactScalars", JsonSerializerTest::compactScalars);
        add(suite, "compactNumbers", JsonSerializerTest::compactNumbers);
        add(suite, "compactDecimalFormatting", JsonSerializerTest::compactDecimalFormatting);
        add(suite, "compactStringEscapes", JsonSerializerTest::compactStringEscapes);
        add(suite, "everyControlCharacterIsEscaped", JsonSerializerTest::everyControlCharacterIsEscaped);
        add(suite, "slashAndDelAreNotEscaped", JsonSerializerTest::slashAndDelAreNotEscaped);
        add(suite, "unicodePassesThrough", JsonSerializerTest::unicodePassesThrough);
        add(suite, "loneSurrogatesAreEscaped", JsonSerializerTest::loneSurrogatesAreEscaped);
        add(suite, "compactContainers", JsonSerializerTest::compactContainers);
        add(suite, "compactNested", JsonSerializerTest::compactNested);
        add(suite, "objectKeysAreEscaped", JsonSerializerTest::objectKeysAreEscaped);
        add(suite, "nonFiniteNumbersAreRejected", JsonSerializerTest::nonFiniteNumbersAreRejected);
        // pretty (64-71)
        add(suite, "prettyEmptyContainers", JsonSerializerTest::prettyEmptyContainers);
        add(suite, "prettySimpleObject", JsonSerializerTest::prettySimpleObject);
        add(suite, "prettyScalars", JsonSerializerTest::prettyScalars);
        add(suite, "prettyArray", JsonSerializerTest::prettyArray);
        add(suite, "prettyNestedIndentation", JsonSerializerTest::prettyNestedIndentation);
        add(suite, "prettyCustomIndentSize", JsonSerializerTest::prettyCustomIndentSize);
        add(suite, "prettyTabIndent", JsonSerializerTest::prettyTabIndent);
        add(suite, "prettySortKeys", JsonSerializerTest::prettySortKeys);
        add(suite, "prettyTrailingNewline", JsonSerializerTest::prettyTrailingNewline);
        add(suite, "prettyZeroIndent", JsonSerializerTest::prettyZeroIndent);
        add(suite, "prettyNullConfigUsesDefaults", JsonSerializerTest::prettyNullConfigUsesDefaults);
        add(suite, "prettyRejectsNonFinite", JsonSerializerTest::prettyRejectsNonFinite);
        add(suite, "configValidationAndWithers", JsonSerializerTest::configValidationAndWithers);
        // stringify (72-78)
        add(suite, "stringifyNative", JsonSerializerTest::stringifyNative);
        add(suite, "stringifyPrettyNative", JsonSerializerTest::stringifyPrettyNative);
        add(suite, "stringifyRejectsNonJsonTypes", JsonSerializerTest::stringifyRejectsNonJsonTypes);
        // round trips (79-83)
        add(suite, "parseThenSerialize", JsonSerializerTest::parseThenSerialize);
        add(suite, "complexRoundTrip", JsonSerializerTest::complexRoundTrip);
        add(suite, "escapesRoundTrip", JsonSerializerTest::escapesRoundTrip);
        add(suite, "numbersRoundTrip", JsonSerializerTest::numbersRoundTrip);
        add(suite, "emptyContainersRoundTrip", JsonSerializerTest::emptyContainersRoundTrip);
        add(suite, "prettyOutputParsesBackToSameValue", JsonSerializerTest::prettyOutputParsesBackToSameValue);
        add(suite, "unicodeRoundTrip", JsonSerializerTest::unicodeRoundTrip);
        add(suite, "deepNestingIsReportedNotCrashed", JsonSerializerTest::deepNestingIsReportedNotCrashed);
        add(suite, "errorTypes", JsonSerializerTest::errorTypes);
        System.exit(L0Runner.runMain(suite, args));
    }

    private static void add(Suite suite, String id, Runnable body) {
        suite.add(id, ctx -> {
            try {
                body.run();
                return Verdict.PASS;
            } catch (BootstrapAssertionError e) {
                return Verdict.fail(FailureIds.NOT_DEEP_EQUAL, e.getMessage());
            }
        });
    }

    // ------------------------------------------------------------------ helpers

    private static String ser(JsonValue v) {
        return JsonSerializer.serialize(v);
    }

    private static JsonString str(String s) {
        return new JsonString(s);
    }

    private static JsonNumber num(long n) {
        return JsonNumber.of(n);
    }

    private static JsonObject obj(Object... kv) {
        Map<String, JsonValue> m = new LinkedHashMap<>();
        for (int i = 0; i < kv.length; i += 2) {
            m.put((String) kv[i], (JsonValue) kv[i + 1]);
        }
        return new JsonObject(m);
    }

    private static JsonArray arr(JsonValue... v) {
        return new JsonArray(List.of(v));
    }

    private static boolean serializerFails(Runnable r) {
        try {
            r.run();
            return false;
        } catch (JsonSerializerError e) {
            return true;
        }
    }

    // ------------------------------------------------------------------ compact

    static void compactScalars() {
        expect(ser(JsonNull.INSTANCE)).toBe("null");
        expect(ser(JsonBool.TRUE)).toBe("true");
        expect(ser(JsonBool.FALSE)).toBe("false");
        expect(ser(str("hello"))).toBe("\"hello\"");
        expect(ser(str(""))).toBe("\"\"");
    }

    static void compactNumbers() {
        expect(ser(num(42))).toBe("42");
        expect(ser(num(-5))).toBe("-5");
        expect(ser(num(0))).toBe("0");
        expect(ser(num(Long.MIN_VALUE))).toBe("-9223372036854775808");
        expect(ser(JsonNumber.of(new BigInteger("123456789012345678901234567890"))))
                .toBe("123456789012345678901234567890");
    }

    static void compactDecimalFormatting() {
        expect(ser(JsonNumber.of(3.14))).toBe("3.14");
        expect(ser(JsonNumber.of(-0.5))).toBe("-0.5");
        expect(ser(JsonNumber.of(1.0))).toBe("1.0"); // stays a decimal
        expect(ser(JsonNumber.of(0.0))).toBe("0.0");
        expect(ser(JsonNumber.of(-0.0))).toBe("-0.0");
        expect(ser(JsonNumber.of(1e10))).toBe("1.0e10");
        expect(ser(JsonNumber.of(1.5e-7))).toBe("1.5e-7");
        expect(ser(JsonNumber.of(Double.MAX_VALUE))).toBe("1.7976931348623157e308");
        expect(ser(JsonNumber.of(0.1))).toBe("0.1");
    }

    static void compactStringEscapes() {
        expect(ser(str("a\nb"))).toBe("\"a\\nb\"");
        expect(ser(str("say \"hi\""))).toBe("\"say \\\"hi\\\"\"");
        expect(ser(str("a\\b"))).toBe("\"a\\\\b\"");
        expect(ser(str("\t"))).toBe("\"\\t\"");
        expect(ser(str("\r"))).toBe("\"\\r\"");
        expect(ser(str("\b"))).toBe("\"\\b\"");
        expect(ser(str("\f"))).toBe("\"\\f\"");
        expect(ser(str("\u0000"))).toBe("\"\\u0000\"");
        expect(ser(str("\u001f"))).toBe("\"\\u001f\"");
    }

    static void everyControlCharacterIsEscaped() {
        for (char c = 0; c < 0x20; c++) {
            String out = ser(str(String.valueOf(c)));
            // No raw control character may survive in the output.
            for (char o : out.toCharArray()) {
                expect(o >= 0x20).toBeTrue();
            }
            expect(out.charAt(1)).toBe('\\');
            expect(JsonValues.parse(out)).toBe(str(String.valueOf(c)));
        }
    }

    static void slashAndDelAreNotEscaped() {
        expect(ser(str("a/b"))).toBe("\"a/b\"");
        expect(ser(str("\u007f"))).toBe("\"\u007f\"");
    }

    static void unicodePassesThrough() {
        expect(ser(str("caf\u00e9 \u4e2d\u6587"))).toBe("\"caf\u00e9 \u4e2d\u6587\"");
        // A valid surrogate pair (U+1F600) is preserved, not split or escaped.
        expect(ser(str("\uD83D\uDE00"))).toBe("\"\uD83D\uDE00\"");
        expect(ser(str("a\uD83D\uDE00b"))).toBe("\"a\uD83D\uDE00b\"");
    }

    static void loneSurrogatesAreEscaped() {
        expect(ser(str("\uD83D"))).toBe("\"\\ud83d\"");
        expect(ser(str("\uDE00"))).toBe("\"\\ude00\"");
        expect(ser(str("\uD83Dx"))).toBe("\"\\ud83dx\"");
        expect(ser(str("\uDE00\uD83D"))).toBe("\"\\ude00\\ud83d\"");
    }

    static void compactContainers() {
        expect(ser(obj())).toBe("{}");
        expect(ser(arr())).toBe("[]");
        expect(ser(obj("a", num(1)))).toBe("{\"a\":1}");
        expect(ser(arr(num(1)))).toBe("[1]");
        expect(ser(arr(num(1), num(2), num(3)))).toBe("[1,2,3]");
        expect(ser(obj("a", num(1), "b", JsonBool.TRUE))).toBe("{\"a\":1,\"b\":true}");
    }

    static void compactNested() {
        JsonValue v = obj(
                "users", arr(obj("name", str("Alice"), "tags", arr()), obj("name", str("Bob"), "meta", obj())),
                "n", JsonNull.INSTANCE);
        expect(ser(v)).toBe(
                "{\"users\":[{\"name\":\"Alice\",\"tags\":[]},{\"name\":\"Bob\",\"meta\":{}}],\"n\":null}");
    }

    static void objectKeysAreEscaped() {
        expect(ser(obj("a\"b\n", num(1)))).toBe("{\"a\\\"b\\n\":1}");
    }

    static void nonFiniteNumbersAreRejected() {
        expect(serializerFails(() -> ser(JsonNumber.of(Double.POSITIVE_INFINITY)))).toBeTrue();
        expect(serializerFails(() -> ser(JsonNumber.of(Double.NEGATIVE_INFINITY)))).toBeTrue();
        expect(serializerFails(() -> ser(JsonNumber.of(Double.NaN)))).toBeTrue();
        expect(serializerFails(() -> ser(arr(num(1), JsonNumber.of(Double.NaN))))).toBeTrue();
        expect(serializerFails(() -> ser(obj("k", JsonNumber.of(Double.POSITIVE_INFINITY))))).toBeTrue();
    }

    // ------------------------------------------------------------------ pretty

    static void prettyEmptyContainers() {
        expect(JsonSerializer.serializePretty(obj())).toBe("{}");
        expect(JsonSerializer.serializePretty(arr())).toBe("[]");
        expect(JsonSerializer.serializePretty(obj("a", arr(), "b", obj())))
                .toBe("{\n  \"a\": [],\n  \"b\": {}\n}");
    }

    static void prettySimpleObject() {
        expect(JsonSerializer.serializePretty(obj("a", num(1)))).toBe("{\n  \"a\": 1\n}");
        expect(JsonSerializer.serializePretty(obj("name", str("Alice"))))
                .toBe("{\n  \"name\": \"Alice\"\n}");
    }

    static void prettyArray() {
        expect(JsonSerializer.serializePretty(arr(num(1), num(2)))).toBe("[\n  1,\n  2\n]");
    }

    static void prettyScalars() {
        expect(JsonSerializer.serializePretty(num(1))).toBe("1");
    }

    static void prettyNestedIndentation() {
        JsonValue v = obj("a", obj("b", arr(num(1), obj("c", JsonNull.INSTANCE))));
        String expected = String.join("\n",
                "{",
                "  \"a\": {",
                "    \"b\": [",
                "      1,",
                "      {",
                "        \"c\": null",
                "      }",
                "    ]",
                "  }",
                "}");
        expect(JsonSerializer.serializePretty(v)).toBe(expected);
        expect(JsonSerializer.serializePretty(v, SerializerConfig.defaults())).toBe(expected);
    }

    static void prettyCustomIndentSize() {
        SerializerConfig four = SerializerConfig.defaults().withIndentSize(4);
        expect(JsonSerializer.serializePretty(obj("a", arr(num(1))), four))
                .toBe("{\n    \"a\": [\n        1\n    ]\n}");
    }

    static void prettyTabIndent() {
        SerializerConfig tabs = new SerializerConfig(1, '\t', false, false);
        expect(JsonSerializer.serializePretty(obj("a", arr(num(1))), tabs))
                .toBe("{\n\t\"a\": [\n\t\t1\n\t]\n}");
    }

    static void prettySortKeys() {
        JsonValue v = obj("b", num(2), "a", obj("z", num(1), "y", num(2)), "C", num(3));
        SerializerConfig sorted = SerializerConfig.defaults().withSortKeys(true);
        expect(JsonSerializer.serializePretty(v, sorted)).toBe(String.join("\n",
                "{",
                "  \"C\": 3,",
                "  \"a\": {",
                "    \"y\": 2,",
                "    \"z\": 1",
                "  },",
                "  \"b\": 2",
                "}"));
        // Default keeps insertion order.
        expect(JsonSerializer.serializePretty(v).indexOf("\"b\"")).toBeLessThan(
                JsonSerializer.serializePretty(v).indexOf("\"a\""));
    }

    static void prettyTrailingNewline() {
        SerializerConfig nl = SerializerConfig.defaults().withTrailingNewline(true);
        expect(JsonSerializer.serializePretty(obj("a", num(1)), nl)).toBe("{\n  \"a\": 1\n}\n");
        expect(JsonSerializer.serializePretty(arr(), nl)).toBe("[]\n");
        // Exactly one newline, only at the end of the whole document.
        String out = JsonSerializer.serializePretty(arr(arr(num(1))), nl);
        expect(out).toBe("[\n  [\n    1\n  ]\n]\n");
    }

    static void prettyZeroIndent() {
        SerializerConfig flat = SerializerConfig.defaults().withIndentSize(0);
        expect(JsonSerializer.serializePretty(obj("a", arr(num(1), num(2))), flat))
                .toBe("{\n\"a\": [\n1,\n2\n]\n}");
    }

    static void prettyNullConfigUsesDefaults() {
        expect(JsonSerializer.serializePretty(arr(num(1)), null)).toBe("[\n  1\n]");
    }

    static void prettyRejectsNonFinite() {
        expect(serializerFails(() -> JsonSerializer.serializePretty(arr(JsonNumber.of(Double.NaN))))).toBeTrue();
    }

    static void configValidationAndWithers() {
        expect(serializerFails(() -> new SerializerConfig(-1, ' ', false, false))).toBeTrue();
        expect(serializerFails(() -> new SerializerConfig(2, 'x', false, false))).toBeTrue();
        expect(serializerFails(() -> SerializerConfig.defaults().withIndentChar('-'))).toBeTrue();
        SerializerConfig d = SerializerConfig.defaults();
        expect(d.indentSize()).toBe(2);
        expect(d.indentChar()).toBe(' ');
        expect(d.sortKeys()).toBeFalse();
        expect(d.trailingNewline()).toBeFalse();
        expect(d.withIndentChar('\t').indentChar()).toBe('\t');
        expect(d.withIndentSize(3).indentSize()).toBe(3);
        expect(d.withSortKeys(true).sortKeys()).toBeTrue();
        expect(d.withTrailingNewline(true).trailingNewline()).toBeTrue();
        expect(d.withSortKeys(true)).not().toBe(d);
    }

    // ------------------------------------------------------------------ stringify

    static void stringifyNative() {
        Map<String, Object> m = new LinkedHashMap<>();
        m.put("name", "Alice");
        m.put("age", 30);
        expect(JsonSerializer.stringify(m)).toBe("{\"name\":\"Alice\",\"age\":30}");
        expect(JsonSerializer.stringify(List.of(1, 2))).toBe("[1,2]");
        expect(JsonSerializer.stringify("hello")).toBe("\"hello\"");
        expect(JsonSerializer.stringify(42)).toBe("42");
        expect(JsonSerializer.stringify(true)).toBe("true");
        expect(JsonSerializer.stringify(null)).toBe("null");
        expect(JsonSerializer.stringify(2.5)).toBe("2.5");
        expect(JsonSerializer.stringify(new Object[] {1, "a"})).toBe("[1,\"a\"]");
    }

    static void stringifyPrettyNative() {
        expect(JsonSerializer.stringifyPretty(Map.of("a", 1))).toBe("{\n  \"a\": 1\n}");
        expect(JsonSerializer.stringifyPretty(List.of(1), SerializerConfig.defaults().withIndentSize(1)))
                .toBe("[\n 1\n]");
    }

    static void stringifyRejectsNonJsonTypes() {
        boolean threw = false;
        try {
            JsonSerializer.stringify(new Object());
        } catch (JsonValueError e) {
            threw = true;
        }
        expect(threw).toBeTrue();
        expect(serializerFails(() -> JsonSerializer.stringify(Double.NaN))).toBeTrue();
    }

    // ------------------------------------------------------------------ round trips

    private static String roundTrip(String text) {
        return JsonSerializer.stringify(JsonValues.parseNative(text));
    }

    static void parseThenSerialize() {
        expect(roundTrip("{\"a\":1}")).toBe("{\"a\":1}");
        expect(roundTrip(" { \"a\" : 1 , \"b\" : [ ] } ")).toBe("{\"a\":1,\"b\":[]}");
    }

    static void complexRoundTrip() {
        String text = "{\"id\":7,\"name\":\"Ann\",\"scores\":[1.5,2,-300.0],"
                + "\"nested\":{\"ok\":true,\"none\":null,\"list\":[[],{}]}}";
        expect(roundTrip(text)).toBe(text);
    }

    static void escapesRoundTrip() {
        String text = "\"q\\\" b\\\\ s/ \\b\\f\\n\\r\\t \\u0001\\u001f\"";
        JsonValue parsed = JsonValues.parse(text);
        String again = ser(parsed);
        expect(again).toBe("\"q\\\" b\\\\ s/ \\b\\f\\n\\r\\t \\u0001\\u001f\"");
        expect(JsonValues.parse(again)).toBe(parsed);
    }

    static void numbersRoundTrip() {
        expect(roundTrip("[0,1,-1,42,3.5,-0.25,100000000000000000000]"))
                .toBe("[0,1,-1,42,3.5,-0.25,100000000000000000000]");
        // 1e10 is a decimal, and a decimal serializes back as a decimal.
        expect(roundTrip("1e10")).toBe("1.0e10");
        JsonValue once = JsonValues.parse("1e10");
        expect(JsonValues.parse(ser(once))).toBe(once);
        expect(JsonValues.parse(ser(JsonNumber.of(1.0)))).toBe(JsonNumber.of(1.0));
    }

    static void emptyContainersRoundTrip() {
        expect(roundTrip("{}")).toBe("{}");
        expect(roundTrip("[]")).toBe("[]");
        expect(roundTrip("[[],{},[{}]]")).toBe("[[],{},[{}]]");
    }

    static void prettyOutputParsesBackToSameValue() {
        JsonValue v = JsonValues.parse("{\"a\":[1,2,{\"b\":null}],\"c\":\"x\\ny\",\"d\":{},\"e\":[]}");
        expect(JsonValues.parse(JsonSerializer.serializePretty(v))).toBe(v);
        SerializerConfig cfg = new SerializerConfig(1, '\t', true, true);
        expect(JsonValues.parse(JsonSerializer.serializePretty(v, cfg))).toBe(v);
    }

    static void unicodeRoundTrip() {
        String text = "[\"caf\u00e9\",\"\u4e2d\u6587\",\"\uD83D\uDE00\"]";
        expect(roundTrip(text)).toBe(text);
        // Escaped input comes back as the literal characters (still equal as values).
        JsonValue escaped = JsonValues.parse("\"\\u00e9\\ud83d\\ude00\"");
        expect(ser(escaped)).toBe("\"\u00e9\uD83D\uDE00\"");
        expect(JsonValues.parse(ser(escaped))).toBe(escaped);
    }

    static void deepNestingIsReportedNotCrashed() {
        // Build nesting far deeper than the stack allows, bypassing the parser.
        JsonValue v = JsonNull.INSTANCE;
        for (int i = 0; i < 200_000; i++) {
            v = new JsonArray(List.of(v));
        }
        JsonValue deep = v;
        expect(serializerFails(() -> JsonSerializer.serialize(deep))).toBeTrue();
        expect(serializerFails(() -> JsonSerializer.serializePretty(deep))).toBeTrue();
    }

    static void errorTypes() {
        JsonSerializerError plain = new JsonSerializerError("m");
        expect(plain.getMessage()).toBe("m");
        expect(plain.getCause()).toBeNull();
        JsonSerializerError wrapped = new JsonSerializerError("m", new RuntimeException("c"));
        expect(wrapped.getCause().getMessage()).toBe("c");
    }
}
